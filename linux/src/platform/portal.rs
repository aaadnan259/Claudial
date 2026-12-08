//! XDG Desktop Portal system color-scheme detection (Dark / Light) with live change
//! monitoring, plus systemd-logind `PrepareForSleep` wake notifications.

use crate::logf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use zbus::blocking::Connection;
use zbus::zvariant::OwnedValue;

/// Queries `org.freedesktop.portal.Settings` for `org.freedesktop.appearance` / `color-scheme`.
/// Returns `true` for light mode (`2`), `false` for dark (`1`) or no preference (`0`).
pub fn system_is_light() -> bool {
    if let Ok(v) = read_portal_color_scheme() {
        return v == 2;
    }
    // Fallback: check GNOME gsettings if portal isn't running.
    if let Ok(out) = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
    {
        let s = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
        if s.contains("prefer-dark") {
            return false;
        }
        if s.contains("prefer-light") {
            return true;
        }
    }
    false
}

fn read_portal_color_scheme() -> zbus::Result<u32> {
    let conn = Connection::session()?;
    let msg = conn.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.Settings"),
        "ReadOne",
        &("org.freedesktop.appearance", "color-scheme"),
    )?;
    let val: OwnedValue = msg.body().deserialize()?;
    extract_u32(&val).ok_or_else(|| zbus::Error::Failure("unexpected color-scheme type".into()))
}

fn extract_u32(val: &OwnedValue) -> Option<u32> {
    if let Ok(v) = u32::try_from(val) {
        return Some(v);
    }
    if let zbus::zvariant::Value::Value(inner) = &**val
        && let Ok(v) = u32::try_from(&**inner)
    {
        return Some(v);
    }
    None
}

/// Queries GNOME Mutter's `DisplayConfig.GetCurrentState` for the primary logical monitor's
/// exact scale factor (including fractional scales like 1.25, 1.333, 1.5, 1.667, 2.0).
/// Returns `None` on non-GNOME desktops.
pub fn mutter_primary_scale() -> Option<f64> {
    use std::collections::HashMap;
    type MonSpec = (String, String, String, String);
    type Mode = (String, i32, i32, f64, f64, Vec<f64>, HashMap<String, OwnedValue>);
    type PhysicalMonitor = (MonSpec, Vec<Mode>, HashMap<String, OwnedValue>);
    type LogicalMonitor = (i32, i32, f64, u32, bool, Vec<MonSpec>, HashMap<String, OwnedValue>);

    let conn = Connection::session().ok()?;
    let msg = conn
        .call_method(
            Some("org.gnome.Mutter.DisplayConfig"),
            "/org/gnome/Mutter/DisplayConfig",
            Some("org.gnome.Mutter.DisplayConfig"),
            "GetCurrentState",
            &(),
        )
        .ok()?;
    let (_serial, _phys, logical_mons, _props): (
        u32,
        Vec<PhysicalMonitor>,
        Vec<LogicalMonitor>,
        HashMap<String, OwnedValue>,
    ) = msg.body().deserialize().ok()?;
    let mut fallback: Option<f64> = None;
    for (_x, _y, scale, _transform, is_primary, _mons, _p) in logical_mons {
        if (0.5..=4.0).contains(&scale) {
            if is_primary {
                return Some(scale);
            }
            if fallback.is_none() {
                fallback = Some(scale);
            }
        }
    }
    fallback
}

/// Spawns lightweight background watchers for:
/// 1. XDG portal `SettingChanged` (dark/light system theme switches),
/// 2. `systemd-logind` `PrepareForSleep(false)` (instant wake recovery after suspend).
pub fn spawn_watchers<FTheme, FWake>(
    is_light: Arc<AtomicBool>,
    on_theme_change: FTheme,
    on_wake: FWake,
) where
    FTheme: Fn(bool) + Send + 'static,
    FWake: Fn() + Send + 'static,
{
    is_light.store(system_is_light(), Ordering::Relaxed);

    // 1. Portal theme watcher on session bus
    let flag = is_light.clone();
    std::thread::Builder::new()
        .name("portal-theme".into())
        .spawn(move || {
            let Ok(conn) = Connection::session() else { return };
            let rule = match zbus::MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .interface("org.freedesktop.portal.Settings")
                .and_then(|b| b.member("SettingChanged"))
                .map(|b| b.build())
            {
                Ok(r) => r,
                Err(_) => return,
            };
            let Ok(iter) = zbus::blocking::MessageIterator::for_match_rule(rule, &conn, None) else {
                return;
            };
            for msg in iter.flatten() {
                if let Ok((ns, key, val)) = msg.body().deserialize::<(String, String, OwnedValue)>()
                    && ns == "org.freedesktop.appearance"
                    && key == "color-scheme"
                    && let Some(code) = extract_u32(&val)
                {
                    let light = code == 2;
                    if flag.swap(light, Ordering::Relaxed) != light {
                        on_theme_change(light);
                    }
                }
            }
        })
        .ok();

    // 2. systemd-logind PrepareForSleep watcher on system bus
    std::thread::Builder::new()
        .name("logind-wake".into())
        .spawn(move || {
            let Ok(conn) = Connection::system() else { return };
            let rule = match zbus::MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .interface("org.freedesktop.login1.Manager")
                .and_then(|b| b.member("PrepareForSleep"))
                .map(|b| b.build())
            {
                Ok(r) => r,
                Err(_) => return,
            };
            let Ok(iter) = zbus::blocking::MessageIterator::for_match_rule(rule, &conn, None) else {
                return;
            };
            for msg in iter.flatten() {
                if let Ok(sleeping) = msg.body().deserialize::<bool>()
                    && !sleeping
                {
                    logf!("wake detected (logind PrepareForSleep)");
                    on_wake();
                }
            }
        })
        .ok();
}
