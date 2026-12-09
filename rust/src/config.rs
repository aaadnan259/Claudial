//! Paths, settings (config.json), runtime state (state.json), and the rotating log file.

use serde_json::{Map, Value, json};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// The app's name on disk: `%APPDATA%\Claudial`, `%LOCALAPPDATA%\Programs\Claudial\Claudial.exe`.
pub const APP: &str = "Claudial";
/// Legacy folder name before the Claudial rename, copied once into the new one (see `migrate_legacy`).
pub const LEGACY_APP: &str = "ClaudeUsageWidget";
/// Identifiers that deliberately keep the old name, so an upgrade replaces the running copy
/// and the "Start with Windows" entry instead of adding a second one, and pinned taskbar
/// items keep working: the AppUserModelID, the single-instance mutex and the Run value.
pub const AUMID: &str = "ClaudeUsageWidget";

pub fn data_dir() -> PathBuf {
    // CUW_DATA_DIR (testing only): keep a test instance's files away from the real ones.
    if let Some(d) = std::env::var_os("CUW_DATA_DIR") {
        let d = PathBuf::from(d);
        let _ = fs::create_dir_all(&d);
        return d;
    }
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(home_dir);
    let d = base.join(APP);
    static MIGRATED: OnceLock<()> = OnceLock::new();
    MIGRATED.get_or_init(|| {
        migrate_legacy(&base.join(LEGACY_APP), &d);
    });
    let _ = fs::create_dir_all(&d);
    d
}

/// Files carried over from the pre-rename data folder. widget.log starts afresh.
const MIGRATED_FILES: [&str; 3] = ["config.json", "state.json", "history.jsonl"];

/// One-time migration: if `new` has no config.json yet and `old` exists, copy
/// settings, state, and history across (leaving the old folder untouched). Returns whether it copied.
pub fn migrate_legacy(old: &std::path::Path, new: &std::path::Path) -> bool {
    if new.join("config.json").exists() || !old.is_dir() {
        return false;
    }
    if fs::create_dir_all(new).is_err() {
        return false;
    }
    let mut copied = false;
    for f in MIGRATED_FILES {
        let src = old.join(f);
        if src.is_file() && fs::copy(&src, new.join(f)).is_ok() {
            copied = true;
        }
    }
    copied
}

#[cfg(test)]
mod migrate_tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cuw-migrate-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn copies_settings_state_and_history_once() {
        let root = temp("copy");
        let (old, new) = (root.join(LEGACY_APP), root.join(APP));
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("config.json"), r#"{"theme":"light"}"#).unwrap();
        fs::write(old.join("state.json"), "{}").unwrap();
        fs::write(old.join("history.jsonl"), "{\"t\":1}
").unwrap();
        fs::write(old.join("widget.log"), "old log").unwrap();
        assert!(migrate_legacy(&old, &new));
        assert_eq!(fs::read_to_string(new.join("config.json")).unwrap(), r#"{"theme":"light"}"#);
        assert!(new.join("state.json").is_file() && new.join("history.jsonl").is_file());
        assert!(!new.join("widget.log").exists(), "the log starts afresh");
        assert!(old.join("config.json").is_file(), "the old folder is left as it was");
        // a second run (and any later change in the new folder) is never overwritten
        fs::write(new.join("config.json"), r#"{"theme":"dark"}"#).unwrap();
        assert!(!migrate_legacy(&old, &new));
        assert_eq!(fs::read_to_string(new.join("config.json")).unwrap(), r#"{"theme":"dark"}"#);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn nothing_to_do_without_an_old_folder() {
        let root = temp("none");
        assert!(!migrate_legacy(&root.join(LEGACY_APP), &root.join(APP)));
        assert!(!root.join(APP).exists());
    }
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

/// Claude Code's folder: `CLAUDE_CONFIG_DIR` if set (Claude Code keeps its sign-in and
/// transcripts there instead), else `%USERPROFILE%\.claude`. The same rule as the Mac app.
pub fn claude_dir() -> PathBuf {
    claude_dir_from(std::env::var_os("CLAUDE_CONFIG_DIR"), home_dir())
}
fn claude_dir_from(config_dir: Option<std::ffi::OsString>, home: PathBuf) -> PathBuf {
    match config_dir {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => home.join(".claude"),
    }
}

#[cfg(test)]
mod claude_dir_tests {
    use super::*;

    #[test]
    fn claude_config_dir_wins_when_set() {
        let home = PathBuf::from(r"C:\Users\u");
        assert_eq!(claude_dir_from(None, home.clone()), PathBuf::from(r"C:\Users\u\.claude"));
        assert_eq!(claude_dir_from(Some("".into()), home.clone()), PathBuf::from(r"C:\Users\u\.claude"));
        assert_eq!(claude_dir_from(Some(r"D:\cc".into()), home), PathBuf::from(r"D:\cc"));
    }
}
pub fn creds_path() -> PathBuf {
    // CUW_CREDS_PATH (testing only): a fake credentials file for the mock-server tests.
    if let Some(p) = std::env::var_os("CUW_CREDS_PATH") {
        return PathBuf::from(p);
    }
    claude_dir().join(".credentials.json")
}
pub fn projects_dir() -> PathBuf {
    // CUW_PROJECTS_DIR (testing only): read Claude Code logs from another folder.
    if let Some(p) = std::env::var_os("CUW_PROJECTS_DIR") {
        return PathBuf::from(p);
    }
    claude_dir().join("projects")
}
pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}
pub fn state_path() -> PathBuf {
    data_dir().join("state.json")
}
pub fn history_path() -> PathBuf {
    data_dir().join("history.jsonl")
}
pub fn log_path() -> PathBuf {
    data_dir().join("widget.log")
}

pub fn default_config() -> Map<String, Value> {
    let v = json!({
        "limits_refresh_seconds": 120,
        "logs_refresh_seconds": 5,
        "alert_thresholds": [75, 90],
        "alert_on_reset": true,
        "alert_on_forecast": true,
        "dim_when_idle": true,
        "hide_in_fullscreen": true,
        "taskbar_button": true,
        "show_model_limits": false,
        "pill_style": "bars",
        "theme": "auto",
        "icon_theme": "dark",
        "margin_px": 8,
        "show_only_when_using": true
    });
    match v {
        Value::Object(m) => m,
        _ => unreachable!(),
    }
}

pub fn load_json(path: &PathBuf) -> Option<Value> {
    let s = fs::read_to_string(path).ok()?;
    serde_json::from_str(s.trim_start_matches('\u{feff}')).ok()
}

pub fn save_json(path: &PathBuf, v: &Value) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    // On failure, don't leave the temp file behind: for the credentials file it would hold
    // a live sign-in.
    let r = fs::write(&tmp, serde_json::to_string_pretty(v).unwrap_or_default()).and_then(|_| fs::rename(&tmp, path));
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    r
}

fn same_kind(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.is_f64() == y.is_f64(),
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

pub fn icon_theme_of(v: &str) -> &'static str {
    if v == "light" { "light" } else { "dark" }
}

#[cfg(test)]
mod save_json_tests {
    use super::*;

    #[test]
    fn a_failed_save_leaves_no_temp_file() {
        let dir = std::env::temp_dir().join(format!("cuw-save-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        // The target is a folder, so the final rename fails after the temp file is written.
        let target = dir.join("creds.json");
        fs::create_dir_all(&target).unwrap();
        assert!(save_json(&target, &json!({"secret": "x"})).is_err());
        assert!(!dir.join("creds.json.tmp").exists(), "the temp copy must be removed");
        // A normal save still works and leaves only the file.
        let ok = dir.join("ok.json");
        save_json(&ok, &json!({"a": 1})).unwrap();
        assert_eq!(load_json(&ok), Some(json!({"a": 1})));
        assert!(!dir.join("ok.json.tmp").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod icon_theme_tests {
    use super::*;

    #[test]
    fn defaults_to_dark_and_falls_back_on_bad_values() {
        assert_eq!(default_config()["icon_theme"], json!("dark"));
        let s = Store::for_tests();
        assert_eq!(s.icon_theme(), "dark");
        s.update_cfg_in_memory("icon_theme", json!("light"));
        assert_eq!(s.icon_theme(), "light");
        for bad in [json!("purple"), json!(""), json!(true), json!(2)] {
            s.update_cfg_in_memory("icon_theme", bad);
            assert_eq!(s.icon_theme(), "dark");
        }
        // update_cfg (what Settings saves through) rejects a value of the wrong type
        let s = Store::for_tests();
        let mut ch = Map::new();
        ch.insert("icon_theme".into(), json!(1));
        s.update_cfg(&ch);
        assert_eq!(s.cfg_str("icon_theme"), "dark");
    }
}

/// Thread-safe settings + runtime state.
pub struct Store {
    cfg: Mutex<Map<String, Value>>,
    pub state: Mutex<Map<String, Value>>,
    /// false for --demo and tests: settings and state changes stay in memory, so a demo
    /// run never rewrites the user's config.json / state.json.
    persist: bool,
}

impl Store {
    pub fn load(persist: bool) -> Store {
        let defaults = default_config();
        let mut cfg = defaults.clone();
        let user = load_json(&config_path());
        if let Some(Value::Object(u)) = &user {
            for (k, v) in u {
                if let Some(d) = defaults.get(k)
                    && same_kind(d, v) {
                        cfg.insert(k.clone(), v.clone());
                    }
            }
        }
        if persist && user.as_ref() != Some(&Value::Object(cfg.clone())) {
            let _ = save_json(&config_path(), &Value::Object(cfg.clone()));
        }
        let state = match load_json(&state_path()) {
            Some(Value::Object(m)) => m,
            _ => Map::new(),
        };
        Store { cfg: Mutex::new(cfg), state: Mutex::new(state), persist }
    }

    /// In-memory store for tests.
    #[cfg(test)]
    pub fn for_tests() -> Store {
        Store { cfg: Mutex::new(default_config()), state: Mutex::new(Map::new()), persist: false }
    }

    #[cfg(test)]
    pub fn update_cfg_in_memory(&self, k: &str, v: Value) {
        self.cfg.lock().unwrap().insert(k.into(), v);
    }

    pub fn cfg(&self) -> Map<String, Value> {
        self.cfg.lock().unwrap().clone()
    }
    pub fn cfg_u64(&self, k: &str) -> u64 {
        self.cfg.lock().unwrap().get(k).and_then(Value::as_u64).unwrap_or(0)
    }
    pub fn cfg_bool(&self, k: &str) -> bool {
        self.cfg.lock().unwrap().get(k).and_then(Value::as_bool).unwrap_or(false)
    }
    pub fn cfg_str(&self, k: &str) -> String {
        self.cfg.lock().unwrap().get(k).and_then(Value::as_str).unwrap_or("").to_string()
    }
    /// The "App icon" setting: "light" only when set to exactly that, else the default
    /// "dark" (a hand-edited "purple" or a missing key can't leave the app without an icon).
    pub fn icon_theme(&self) -> &'static str {
        icon_theme_of(&self.cfg_str("icon_theme"))
    }

    pub fn update_cfg(&self, changes: &Map<String, Value>) {
        let defaults = default_config();
        let snapshot = {
            let mut cfg = self.cfg.lock().unwrap();
            for (k, v) in changes {
                if let Some(d) = defaults.get(k)
                    && same_kind(d, v) {
                        cfg.insert(k.clone(), v.clone());
                    }
            }
            cfg.clone()
        };
        if self.persist {
            let _ = save_json(&config_path(), &Value::Object(snapshot));
        }
    }

    pub fn save_state(&self) {
        if !self.persist {
            return;
        }
        let snapshot = self.state.lock().unwrap().clone();
        if let Err(e) = save_json(&state_path(), &Value::Object(snapshot)) {
            log(&format!("WARNING state save: {e}"));
        }
    }
}

// log
static LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

/// Append a line to widget.log (rotates at 512 KB).
/// Never pass secrets here.
pub fn log(msg: &str) {
    if cfg!(test) {
        return; // keep test noise out of the real log
    }
    let _g = LOG_LOCK.get_or_init(|| Mutex::new(())).lock();
    let p = log_path();
    if fs::metadata(&p).map(|m| m.len() > 512_000).unwrap_or(false) {
        let _ = fs::rename(&p, p.with_extension("log.1"));
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&p) {
        let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let level = if msg.starts_with("WARNING") || msg.starts_with("ERROR") { "" } else { "INFO " };
        let one_line = msg.replace("\r\n", " | ").replace('\n', " | ");
        let _ = writeln!(f, "{ts} {level}{one_line} [rust]");
    }
}

#[macro_export]
macro_rules! logf {
    ($($t:tt)*) => { $crate::config::log(&format!($($t)*)) };
}
