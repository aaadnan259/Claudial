//! `Claudial.exe --install` / `--uninstall`, each with an optional `--quiet` (no message
//! box: the exit code and widget.log say what happened).
//!
//! Install: closes any running instance, copies the program to %LOCALAPPDATA%\Programs\Claudial,
//! creates shortcuts carrying the app's AppUserModelID (so a pinned shortcut and the running
//! widget share one taskbar icon), lists Claudial in Windows' installed apps and launches it.
//! A first install also adds the Desktop shortcut and turns on "Start with Windows"; an update
//! keeps whatever the user has chosen for those two.
//! Upgrades remove legacy "Claude Usage Widget" shortcuts and reuse the Run value name.
//!
//! Uninstall: closes the app and removes all of that. Settings and history stay.

use crate::config::{APP, AUMID};
use crate::logf;
use crate::winutil::{self, wide};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, LPARAM, PROPERTYKEY, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::System::Com::STGM_READWRITE;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RRF_RT_REG_SZ, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHCNE_ASSOCCHANGED, SHCNF_IDLIST,
                                SHChangeNotify, SHGetKnownFolderPath, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MessageBoxW, PostMessageW, WM_CLOSE};
use windows::core::{GUID, HSTRING, Interface, PCWSTR, w};

const NAME: &str = "Claudial";
/// The shortcut name before the rebrand; an install or uninstall removes those shortcuts.
const LEGACY_NAME: &str = "Claude Usage Widget";
/// Claudial's entry in Windows' installed-apps list (per user, so no administrator rights).
const UNINSTALL_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Claudial");
const ICON_DARK: &[u8] = include_bytes!("../../assets/app-dark.ico");
const ICON_LIGHT: &[u8] = include_bytes!("../../assets/app-light.ico");

fn icon_bytes(theme: &str) -> &'static [u8] {
    if theme == "light" { ICON_LIGHT } else { ICON_DARK }
}

/// "app-<theme>-<hash>.ico", from the icon's bytes (FNV-1a). A new file name whenever the
/// picture changes: Explorer caches shortcut icons by path, so reusing one name kept
/// showing the old picture after an update or an "App icon" switch.
fn icon_file_name(theme: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for b in icon_bytes(theme) {
        h = (h ^ *b as u32).wrapping_mul(0x0100_0193);
    }
    format!("app-{}-{h:08x}.ico", crate::config::icon_theme_of(theme))
}

/// Writes the chosen icon into `dir` and deletes every other app*.ico there.
fn write_icon(dir: &Path, theme: &str) -> Result<PathBuf, String> {
    let icon = dir.join(icon_file_name(theme));
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("app") && n.ends_with(".ico") && e.path() != icon {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    std::fs::write(&icon, icon_bytes(theme)).map_err(|e| format!("icon: {e}"))?;
    Ok(icon)
}

/// The saved "App icon" choice, read straight from config.json (the installer runs before
/// any Store exists).
fn saved_icon_theme() -> &'static str {
    let v = crate::config::load_json(&crate::config::config_path());
    crate::config::icon_theme_of(v.as_ref().and_then(|v| v.get("icon_theme")).and_then(|v| v.as_str()).unwrap_or(""))
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

/// Where things go. CUW_INSTALL_TEST=<dir> puts everything (shortcuts too) in that folder
/// and leaves the registry and running widgets alone, for testing.
struct Targets {
    dir: PathBuf,
    start_menu: Option<PathBuf>,
    desktop: Option<PathBuf>,
    /// "Claude Usage Widget" shortcuts from before the rebrand, removed on install.
    legacy_start_menu: Option<PathBuf>,
    legacy_desktop: Option<PathBuf>,
    test: bool,
}

impl Targets {
    fn shortcuts(&self) -> impl Iterator<Item = &PathBuf> {
        self.start_menu.iter().chain(&self.desktop)
    }
    fn legacy(&self) -> impl Iterator<Item = &PathBuf> {
        self.legacy_start_menu.iter().chain(&self.legacy_desktop)
    }
}

fn targets() -> Targets {
    if let Some(t) = std::env::var_os("CUW_INSTALL_TEST") {
        let dir = PathBuf::from(t);
        let at = |name: &str, place: &str| Some(dir.join(format!("{name} ({place}).lnk")));
        return Targets {
            start_menu: at(NAME, "start"), desktop: at(NAME, "desktop"),
            legacy_start_menu: at(LEGACY_NAME, "start"), legacy_desktop: at(LEGACY_NAME, "desktop"),
            dir, test: true,
        };
    }
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default();
    let (menu, desk) = (known_folder(&FOLDERID_Programs), known_folder(&FOLDERID_Desktop));
    let at = |folder: &Option<PathBuf>, name: &str| folder.as_ref().map(|f| f.join(format!("{name}.lnk")));
    Targets {
        dir: local.join("Programs").join(APP),
        start_menu: at(&menu, NAME), desktop: at(&desk, NAME),
        legacy_start_menu: at(&menu, LEGACY_NAME), legacy_desktop: at(&desk, LEGACY_NAME),
        test: false,
    }
}

/// What an earlier install left behind.
#[derive(Clone, Copy, Default)]
struct Found {
    entry: bool,
    program: bool,
    start_menu: bool,
    desktop: bool,
    autostart: bool,
}

impl Found {
    fn look(t: &Targets) -> Found {
        let any = |a: &Option<PathBuf>, b: &Option<PathBuf>| a.iter().chain(b).any(|p| p.is_file());
        Found {
            entry: !t.test && entry_exists(),
            program: exe_path(t).is_file(),
            start_menu: any(&t.start_menu, &t.legacy_start_menu),
            desktop: any(&t.desktop, &t.legacy_desktop),
            autostart: !t.test && winutil::autostart_enabled(),
        }
    }
    /// Versions up to 1.3.0 had no installed-apps entry, so their shortcuts count too. A
    /// program file alone doesn't: their --uninstall left it behind. Nor does autostart
    /// alone, which a copy run from the Downloads folder sets for itself.
    fn is_update(&self) -> bool {
        self.entry || self.start_menu || self.desktop || (self.program && self.autostart)
    }
    /// (Desktop shortcut, "Start with Windows"): both on for a first install, and left as
    /// the user has them on an update.
    fn extras(&self) -> (bool, bool) {
        if self.is_update() { (self.desktop, self.autostart) } else { (true, true) }
    }
}

fn exe_path(t: &Targets) -> PathBuf {
    t.dir.join(format!("{APP}.exe"))
}

fn create_shortcut(lnk: &Path, exe: &Path, icon: &Path) -> windows::core::Result<()> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe.as_os_str()))?;
        link.SetWorkingDirectory(&HSTRING::from(exe.parent().unwrap_or(exe).as_os_str()))?;
        link.SetIconLocation(&HSTRING::from(icon.as_os_str()), 0)?;
        link.SetDescription(&HSTRING::from("Live Claude plan limits above the taskbar"))?;
        let store: IPropertyStore = link.cast()?;
        let key: PROPERTYKEY = PKEY_AppUserModel_ID;
        store.SetValue(&key, &PROPVARIANT::from(AUMID))?;
        store.Commit()?;
        let file: IPersistFile = link.cast()?;
        file.Save(&HSTRING::from(lnk.as_os_str()), true)
    }
}

/// Logs the outcome and, unless quiet, shows it. Returns the exit code.
fn report(result: Result<String, String>, action: &str, quiet: bool) -> i32 {
    let (text, error) = match result {
        Ok(text) => (text, false),
        Err(e) => (format!("{action} failed: {e}"), true),
    };
    logf!("{}{}", if error { "ERROR " } else { "" }, text.replace('\n', " "));
    if !quiet && std::env::var_os("CUW_INSTALL_TEST").is_none() {
        unsafe {
            MessageBoxW(None, &HSTRING::from(text), w!("Claudial"), MB_OK | if error { MB_ICONERROR } else { MB_ICONINFORMATION });
        }
    }
    error as i32
}

/// Ask any running instance (matching host window class) to quit, and wait until its process
/// has ended: until then its .exe can't be replaced or removed.
fn close_running() -> Result<(), String> {
    unsafe {
        for _ in 0..5 {
            let h = match FindWindowW(crate::app::HOST_CLASS, PCWSTR::null()) {
                Ok(h) if !h.is_invalid() => h,
                _ => return Ok(()),
            };
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let process = OpenProcess(PROCESS_SYNCHRONIZE, false, pid);
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            match process {
                Ok(p) => {
                    let ended = WaitForSingleObject(p, 10_000) == WAIT_OBJECT_0;
                    let _ = CloseHandle(p);
                    if !ended {
                        break;
                    }
                }
                Err(_) => std::thread::sleep(Duration::from_millis(1000)),
            }
        }
    }
    Err("Claudial is still running. Quit it (right-click the pill or tray icon) and try again.".into())
}

/// Runs a file operation again for up to 3 s: antivirus can hold a program file for a moment
/// after it's written or its process ends.
fn retry<T>(mut op: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    for _ in 0..12 {
        match op() {
            Ok(v) => return Ok(v),
            Err(_) => std::thread::sleep(Duration::from_millis(250)),
        }
    }
    op()
}

/// Copies next to the target first, then swaps it in, so a failed copy can't leave a broken
/// program where a working one was.
fn replace_program(src: &Path, exe: &Path) -> Result<(), String> {
    let new = exe.with_extension("exe.new");
    let r = std::fs::copy(src, &new).and_then(|_| retry(|| std::fs::rename(&new, exe)));
    r.map_err(|e| {
        let _ = std::fs::remove_file(&new);
        format!("copy to {}: {e}", exe.display())
    })
}

fn entry_exists() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, UNINSTALL_KEY, w!("DisplayName"), RRF_RT_REG_SZ, None, None, None).is_ok() }
}

fn write_entry(dir: &Path, exe: &Path) -> windows::core::Result<()> {
    let text = |name: PCWSTR, value: &str| unsafe {
        let v = wide(value);
        RegSetKeyValueW(HKEY_CURRENT_USER, UNINSTALL_KEY, name, REG_SZ.0, Some(v.as_ptr() as *const _), (v.len() * 2) as u32).ok()
    };
    let number = |name: PCWSTR, value: u32| unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, UNINSTALL_KEY, name, REG_DWORD.0, Some(&value as *const u32 as *const _), 4).ok()
    };
    let exe_text = exe.display();
    text(w!("DisplayVersion"), env!("CARGO_PKG_VERSION"))?;
    text(w!("Publisher"), "aaadnan259")?;
    text(w!("DisplayIcon"), &format!("{exe_text},0"))?;
    text(w!("InstallLocation"), &dir.display().to_string())?;
    text(w!("URLInfoAbout"), "https://github.com/aaadnan259/Claudial")?;
    text(w!("UninstallString"), &format!("\"{exe_text}\" --uninstall"))?;
    text(w!("QuietUninstallString"), &format!("\"{exe_text}\" --uninstall --quiet"))?;
    number(w!("NoModify"), 1)?;
    number(w!("NoRepair"), 1)?;
    number(w!("EstimatedSize"), (std::fs::metadata(exe).map(|m| m.len()).unwrap_or(0) / 1024) as u32)?;
    text(w!("DisplayName"), NAME) // last: an entry without a name isn't listed
}

fn remove_entry() -> windows::core::Result<()> {
    let r = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, UNINSTALL_KEY) };
    if r == ERROR_FILE_NOT_FOUND { Ok(()) } else { r.ok() }
}

/// Installs or updates. Returns the process exit code: 0 = done, 1 = failed.
pub fn install(quiet: bool) -> i32 {
    let t = targets();
    let result = (|| -> Result<String, String> {
        std::fs::create_dir_all(&t.dir).map_err(|e| format!("create {}: {e}", t.dir.display()))?;
        let src = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe = exe_path(&t);
        let found = Found::look(&t);
        let (desktop, autostart) = found.extras();
        if !t.test {
            close_running()?; // the installed .exe may be the one running
        }
        if src.canonicalize().ok() != exe.canonicalize().ok() {
            replace_program(&src, &exe)?;
        }
        let icon = write_icon(&t.dir, saved_icon_theme())?;
        for lnk in t.start_menu.iter().chain(t.desktop.iter().filter(|_| desktop)) {
            create_shortcut(lnk, &exe, &icon).map_err(|e| format!("shortcut {}: {e}", lnk.display()))?;
        }
        for lnk in t.legacy() {
            if std::fs::remove_file(lnk).is_ok() {
                logf!("install: removed the old shortcut {}", lnk.display());
            }
        }
        if !t.test {
            if autostart {
                winutil::set_autostart_to(&exe).map_err(|e| format!("autostart: {e}"))?;
            }
            write_entry(&t.dir, &exe).map_err(|e| format!("installed-apps entry: {e}"))?;
            remove_moved_programs();
            use std::process::{Command, Stdio};
            Command::new(&exe).current_dir(&t.dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
                .spawn().map_err(|e| format!("installed, but couldn't start it: {e}"))?;
        }
        let version = env!("CARGO_PKG_VERSION");
        Ok(if found.is_update() {
            format!("Updated to version {version}.\n\nYour settings, Desktop shortcut and \"Start with Windows\" choice are unchanged.")
        } else {
            format!("Installed version {version} to\n{}\n\nShortcuts are in the Start menu and on the Desktop, and it starts with Windows.", exe.display())
        })
    })();
    report(result, "Install", quiet)
}

/// The "App icon" setting changed: write that icon next to the installed exe and point the
/// existing Start menu / Desktop shortcuts at it (a deleted shortcut isn't recreated).
/// Does nothing unless Claudial is installed there (a portable copy has no shortcuts of
/// its own); with CUW_INSTALL_TEST it works on that test folder instead.
pub fn apply_shortcut_icon(theme: &str) {
    let t = targets();
    if !exe_path(&t).is_file() {
        return;
    }
    let icon = match write_icon(&t.dir, theme) {
        Ok(i) => i,
        Err(e) => {
            logf!("WARNING app icon: {e}");
            return;
        }
    };
    for lnk in t.shortcuts().filter(|l| l.is_file()) {
        if let Err(e) = set_shortcut_icon(lnk, &icon) {
            logf!("WARNING app icon {}: {e}", lnk.display());
        }
    }
    // Explorer and the Start menu redraw shortcut icons when told associations changed.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    logf!("app icon: {theme}");
}

fn set_shortcut_icon(lnk: &Path, icon: &Path) -> windows::core::Result<()> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let file: IPersistFile = link.cast()?;
        file.Load(&HSTRING::from(lnk.as_os_str()), STGM_READWRITE)?;
        link.SetIconLocation(&HSTRING::from(icon.as_os_str()), 0)?;
        file.Save(&HSTRING::from(lnk.as_os_str()), true)
    }
}

const MOVED_PREFIX: &str = "Claudial-uninstalled-";

/// Where a program that is uninstalling itself moves to: on the same drive as the install
/// folder, because Windows can rename a running .exe but not copy-and-delete it.
fn temp_dir() -> PathBuf {
    let local = std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("Temp"));
    local.filter(|d| d.is_dir()).unwrap_or_else(std::env::temp_dir)
}

/// Deletes copies that earlier uninstalls left in the Temp folder.
fn remove_moved_programs() {
    let Ok(rd) = std::fs::read_dir(temp_dir()) else { return };
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.starts_with(MOVED_PREFIX) && n.ends_with(".exe") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Removes the files Claudial put in `dir`, then `dir` itself if nothing else is in it.
/// `running` is this program: if it's the installed copy, Windows won't delete it while it
/// runs, so it moves to `temp` instead.
fn remove_program(dir: &Path, running: &Path, temp: &Path) -> Result<(), String> {
    let exe = dir.join(format!("{APP}.exe"));
    if exe.is_file() {
        let own = exe.canonicalize().ok() == running.canonicalize().ok();
        let moved = temp.join(format!("{MOVED_PREFIX}{}.exe", std::process::id()));
        retry(|| if own { std::fs::rename(&exe, &moved) } else { std::fs::remove_file(&exe) })
            .map_err(|e| format!("remove {}: {e}", exe.display()))?;
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n == format!("{APP}.exe.new") || (n.starts_with("app") && n.ends_with(".ico")) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let _ = std::fs::remove_dir(dir); // fails, as it should, if other files are in there
    Ok(())
}

/// Uninstalls, keeping settings and history. Returns the process exit code. The program goes
/// first: if that fails, the entry and shortcuts are still there to try again with.
pub fn uninstall(quiet: bool) -> i32 {
    let t = targets();
    let result = (|| -> Result<String, String> {
        let running = std::env::current_exe().map_err(|e| e.to_string())?;
        if !t.test {
            close_running()?;
        }
        let temp = if t.test { std::env::temp_dir() } else { temp_dir() };
        let _ = std::env::set_current_dir(&temp); // a folder in use as the current one can't be removed
        remove_moved_programs();
        remove_program(&t.dir, &running, &temp)?;
        for lnk in t.shortcuts().chain(t.legacy()) {
            let _ = std::fs::remove_file(lnk);
        }
        let _ = std::fs::remove_dir(&t.dir); // in an install test the shortcuts were in it
        if !t.test {
            winutil::set_autostart(false).map_err(|e| format!("autostart: {e}"))?;
            remove_entry().map_err(|e| format!("installed-apps entry: {e}"))?;
        }
        Ok(format!("Claudial is uninstalled.\n\nYour settings and history are still in %APPDATA%\\{APP}. Delete that folder to remove them too."))
    })();
    report(result, "Uninstall", quiet)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn first_install_adds_both_extras() {
        assert_eq!(Found::default().extras(), (true, true));
        // up to 1.3.0, --uninstall left the program file behind
        assert_eq!(Found { program: true, ..Default::default() }.extras(), (true, true));
        // a copy run from Downloads turns on autostart for itself, but isn't installed
        assert_eq!(Found { autostart: true, ..Default::default() }.extras(), (true, true));
    }

    #[test]
    fn update_keeps_the_users_choices() {
        let v130 = Found { program: true, start_menu: true, desktop: true, autostart: true, entry: false };
        assert_eq!(v130.extras(), (true, true));
        assert_eq!(Found { desktop: false, ..v130 }.extras(), (false, true));
        assert_eq!(Found { autostart: false, ..v130 }.extras(), (true, false));
        assert_eq!(Found { entry: true, ..Default::default() }.extras(), (false, false));
        // every shortcut deleted, but it still starts with Windows
        assert_eq!(Found { program: true, autostart: true, ..Default::default() }.extras(), (false, true));
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cuw-install-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("app")).unwrap();
        fs::create_dir_all(d.join("temp")).unwrap();
        d
    }

    #[test]
    fn uninstall_removes_only_its_own_files() {
        let root = temp("own");
        let dir = root.join("app");
        for f in ["Claudial.exe", "Claudial.exe.new", "app-dark-12345678.ico"] {
            fs::write(dir.join(f), "x").unwrap();
        }
        fs::write(dir.join("notes.txt"), "mine").unwrap();
        remove_program(&dir, &root.join("elsewhere.exe"), &root.join("temp")).unwrap();
        let left: Vec<_> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, ["notes.txt"]);
        fs::remove_file(dir.join("notes.txt")).unwrap();
        remove_program(&dir, &root.join("elsewhere.exe"), &root.join("temp")).unwrap();
        assert!(!dir.exists(), "an empty folder goes too");
        remove_program(&dir, &root.join("elsewhere.exe"), &root.join("temp")).unwrap(); // nothing left: still fine
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn failed_copy_keeps_the_working_program() {
        let root = temp("copy");
        let exe = root.join("app").join("Claudial.exe");
        fs::write(&exe, "old").unwrap();
        assert!(replace_program(&root.join("missing.exe"), &exe).is_err());
        assert_eq!(fs::read_to_string(&exe).unwrap(), "old");
        fs::write(root.join("new.exe"), "new").unwrap();
        replace_program(&root.join("new.exe"), &exe).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), "new");
        assert!(!exe.with_extension("exe.new").exists());
        let _ = fs::remove_dir_all(&root);
    }
}
