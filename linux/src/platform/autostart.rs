//! XDG Autostart (`~/.config/autostart/claudial.desktop`).

use crate::config::xdg_config_home;
use std::fs;
use std::path::PathBuf;

/// `path` as a desktop-entry `Exec=` program, per the Desktop Entry spec: quoted when it
/// holds a space or another reserved character (inside the quotes `"`, `` ` ``, `$` and `\`
/// get a backslash), `%` doubled (it starts a field code), then backslashes doubled again
/// for the string escaping that's undone first. A plain path is left as it is.
pub fn desktop_exec(path: &str) -> String {
    const RESERVED: &[char] = &[
        ' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(', ')', '`',
    ];
    let path = path.replace('%', "%%");
    if !path.contains(RESERVED) {
        return path;
    }
    let mut quoted = String::from("\"");
    for c in path.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    quoted.replace('\\', "\\\\")
}

pub fn autostart_path() -> PathBuf {
    if let Some(d) = std::env::var_os("CUW_AUTOSTART_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(d).join("claudial.desktop");
    }
    xdg_config_home().join("autostart").join("claudial.desktop")
}

pub fn is_enabled() -> bool {
    is_enabled_at(&autostart_path())
}

pub fn is_enabled_at(p: &std::path::Path) -> bool {
    let Ok(text) = fs::read_to_string(p) else {
        return false;
    };
    !text.lines().any(|l| l.trim().eq_ignore_ascii_case("Hidden=true"))
}

pub fn set_enabled(on: bool, exec_path: &str, icon_name: &str) -> std::io::Result<()> {
    set_enabled_at(&autostart_path(), on, exec_path, icon_name)
}

pub fn set_enabled_at(p: &std::path::Path, on: bool, exec_path: &str, icon_name: &str) -> std::io::Result<()> {
    if !on {
        if p.exists() {
            fs::remove_file(p)?;
        }
        return Ok(());
    }
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent)?;
    }
    let exec = desktop_exec(exec_path);
    let body = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Claudial\n\
         Comment=Your Claude plan limits, always in view\n\
         Exec={exec}\n\
         Icon={icon_name}\n\
         Terminal=false\n\
         Categories=Utility;\n\
         StartupNotify=false\n\
         X-GNOME-Autostart-enabled=true\n"
    );
    fs::write(p, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_autostart_roundtrip() {
        let dir = std::env::temp_dir().join(format!("cuw-linux-autostart-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("claudial.desktop");
        assert!(!is_enabled_at(&p));
        set_enabled_at(&p, true, "/usr/bin/claudial", "claudial-dark").unwrap();
        assert!(is_enabled_at(&p));
        let txt = fs::read_to_string(&p).unwrap();
        assert!(txt.contains("Exec=/usr/bin/claudial"));
        assert!(txt.contains("Icon=claudial-dark"));
        set_enabled_at(&p, false, "/usr/bin/claudial", "claudial-dark").unwrap();
        assert!(!is_enabled_at(&p));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn exec_paths_are_quoted_when_needed() {
        assert_eq!(desktop_exec("/usr/bin/claudial"), "/usr/bin/claudial");
        assert_eq!(desktop_exec("/home/Ann Lee/.local/bin/claudial"), r#""/home/Ann Lee/.local/bin/claudial""#);
        assert_eq!(desktop_exec("/opt/100%/claudial"), "/opt/100%%/claudial");
        // `$` gets a backslash inside the quotes; the backslash is then doubled for the file.
        assert_eq!(desktop_exec("/opt/a$b/claudial"), r#""/opt/a\\$b/claudial""#);
        assert_eq!(desktop_exec(r#"/opt/a"b/claudial"#), r#""/opt/a\\"b/claudial""#);
    }
}
