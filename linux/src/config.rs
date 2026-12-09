//! Paths, settings (config.json), runtime state (state.json), and the rotating log file.

use serde_json::{Map, Value, json};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// User-facing app name and folder name under XDG config (`~/.config/Claudial`).
pub const APP: &str = "Claudial";
/// Legacy folder name before the Claudial rename, copied once into the new one.
pub const LEGACY_APP: &str = "ClaudeUsageWidget";
/// App version (matches Cargo.toml and release tags).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn xdg_config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config"))
}

pub fn xdg_data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local").join("share"))
}

pub fn data_dir() -> PathBuf {
    // CUW_DATA_DIR (testing only): keep a test instance's files away from the real ones.
    if let Some(d) = std::env::var_os("CUW_DATA_DIR")
        && !d.is_empty()
    {
        let d = PathBuf::from(d);
        let _ = fs::create_dir_all(&d);
        return d;
    }
    let base = xdg_config_home();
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
/// settings, state, and history across (leaving the old folder untouched).
pub fn migrate_legacy(old: &Path, new: &Path) -> bool {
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

/// Claude Code's folder: `CLAUDE_CONFIG_DIR` if set, else `~/.claude`.
pub fn claude_dir() -> PathBuf {
    claude_dir_from(std::env::var_os("CLAUDE_CONFIG_DIR"), home_dir())
}

fn claude_dir_from(config_dir: Option<std::ffi::OsString>, home: PathBuf) -> PathBuf {
    match config_dir {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => home.join(".claude"),
    }
}

pub fn creds_path() -> PathBuf {
    // CUW_CREDS_PATH (testing only): a fake credentials file for mock-server tests.
    if let Some(p) = std::env::var_os("CUW_CREDS_PATH")
        && !p.is_empty()
    {
        return PathBuf::from(p);
    }
    claude_dir().join(".credentials.json")
}

pub fn projects_dir() -> PathBuf {
    // CUW_PROJECTS_DIR (testing only): read Claude Code logs from another folder.
    if let Some(p) = std::env::var_os("CUW_PROJECTS_DIR")
        && !p.is_empty()
    {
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
        "show_model_limits": false,
        "menu_bar_shows_weekly": false,
        "theme": "auto",
        "icon_theme": "dark"
    });
    match v {
        Value::Object(m) => m,
        _ => unreachable!(),
    }
}

pub fn load_json(path: &Path) -> Option<Value> {
    let s = fs::read_to_string(path).ok()?;
    serde_json::from_str(s.trim_start_matches('\u{feff}')).ok()
}

pub fn save_json(path: &Path, v: &Value) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    let r = fs::write(&tmp, serde_json::to_string_pretty(v).unwrap_or_default()).and_then(|_| fs::rename(&tmp, path));
    if r.is_err() {
        let _ = fs::remove_file(&tmp); // don't leave a half-saved copy behind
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
                    && same_kind(d, v)
                {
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
        Store {
            cfg: Mutex::new(cfg),
            state: Mutex::new(state),
            persist,
        }
    }

    #[cfg(test)]
    pub fn for_tests() -> Store {
        Store {
            cfg: Mutex::new(default_config()),
            state: Mutex::new(Map::new()),
            persist: false,
        }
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
        self.cfg
            .lock()
            .unwrap()
            .get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }
    pub fn icon_theme(&self) -> &'static str {
        icon_theme_of(&self.cfg_str("icon_theme"))
    }

    pub fn update_cfg(&self, changes: &Map<String, Value>) {
        let defaults = default_config();
        let snapshot = {
            let mut cfg = self.cfg.lock().unwrap();
            for (k, v) in changes {
                if let Some(d) = defaults.get(k)
                    && same_kind(d, v)
                {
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
        let s = self.state.lock().unwrap().clone();
        let _ = save_json(&state_path(), &Value::Object(s));
    }
}

// logging
static LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

pub fn log_line(msg: &str) {
    let _g = LOG_LOCK.get_or_init(|| Mutex::new(())).lock();
    let p = log_path();
    if let Ok(md) = fs::metadata(&p)
        && md.len() > 512 * 1024
    {
        let _ = fs::rename(&p, p.with_extension("log.1"));
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&p) {
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(f, "{now} {msg}");
    }
}

#[macro_export]
macro_rules! logf {
    ($($arg:tt)*) => {
        $crate::config::log_line(&format!($($arg)*))
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cuw-linux-cfg-{name}-{}", std::process::id()));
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
        fs::write(old.join("history.jsonl"), "{\"t\":1}\n").unwrap();
        fs::write(old.join("widget.log"), "old log").unwrap();
        assert!(migrate_legacy(&old, &new));
        assert_eq!(fs::read_to_string(new.join("config.json")).unwrap(), r#"{"theme":"light"}"#);
        assert!(new.join("state.json").is_file() && new.join("history.jsonl").is_file());
        assert!(!new.join("widget.log").exists(), "the log starts afresh");
        assert!(old.join("config.json").is_file(), "the old folder is left as it was");
        fs::write(new.join("config.json"), r#"{"theme":"dark"}"#).unwrap();
        assert!(!migrate_legacy(&old, &new));
        assert_eq!(fs::read_to_string(new.join("config.json")).unwrap(), r#"{"theme":"dark"}"#);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn claude_config_dir_wins_when_set() {
        let home = PathBuf::from("/home/u");
        assert_eq!(claude_dir_from(None, home.clone()), PathBuf::from("/home/u/.claude"));
        assert_eq!(claude_dir_from(Some("".into()), home.clone()), PathBuf::from("/home/u/.claude"));
        assert_eq!(claude_dir_from(Some("/opt/cc".into()), home), PathBuf::from("/opt/cc"));
    }

    #[test]
    fn icon_theme_defaults_to_dark_and_falls_back() {
        assert_eq!(default_config()["icon_theme"], json!("dark"));
        let s = Store::for_tests();
        assert_eq!(s.icon_theme(), "dark");
        s.update_cfg_in_memory("icon_theme", json!("light"));
        assert_eq!(s.icon_theme(), "light");
        for bad in [json!("purple"), json!(""), json!(true), json!(2)] {
            s.update_cfg_in_memory("icon_theme", bad);
            assert_eq!(s.icon_theme(), "dark");
        }
        let s = Store::for_tests();
        let mut ch = Map::new();
        ch.insert("icon_theme".into(), json!(1));
        s.update_cfg(&ch);
        assert_eq!(s.cfg_str("icon_theme"), "dark");
    }
}
