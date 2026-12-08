//! Desktop notifications via `org.freedesktop.Notifications` over session D-Bus,
//! with a graceful fallback to `notify-send`.

use crate::logf;
use std::collections::HashMap;
use std::process::{Command, Stdio};
use zbus::blocking::Connection;
use zbus::zvariant::Value;

pub fn send(title: &str, body: &str, icon: &str) {
    let title = title.to_string();
    let body = body.to_string();
    let icon = icon.to_string();
    std::thread::Builder::new()
        .name("notify".into())
        .spawn(move || {
            if send_dbus(&title, &body, &icon).is_err() {
                let _ = Command::new("notify-send")
                    .args(["-a", "Claudial", "-i", &icon, &title, &body])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        })
        .ok();
}

fn send_dbus(title: &str, body: &str, icon: &str) -> zbus::Result<()> {
    let conn = Connection::session()?;
    let mut hints: HashMap<&str, Value<'_>> = HashMap::new();
    hints.insert("desktop-entry", Value::from("claudial"));
    let actions: Vec<&str> = Vec::new();
    let reply = conn.call_method(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        Some("org.freedesktop.Notifications"),
        "Notify",
        &("Claudial", 0u32, icon, title, body, actions, hints, 6000i32),
    );
    if let Err(ref e) = reply {
        logf!("WARNING D-Bus notification failed: {e}");
    }
    reply.map(|_| ())
}
