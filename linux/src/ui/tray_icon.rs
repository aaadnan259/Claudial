//! Top-bar ring icon and label formatting for StatusNotifierItem (`IconPixmap` + `XAyatanaLabel`).
//! Matches macOS `MenuBarIcon.swift`:
//! - Normal: calm emerald-teal ring (high contrast on both dark and light panels)
//! - 75%+: amber ring; 90%+: red ring
//! - Stale: grey ring with an amber dot in the top-right corner
//! - No data / signed out: empty track

use crate::model::{FreshState, Level, Model};
use crate::platform::tray::TrayState;
use cairo::{Context, Format, ImageSurface, LineCap};
use std::f64::consts::{FRAC_PI_2, TAU};

/// Renders one `size x size` ring icon into network-byte-order (big-endian) ARGB32 bytes
/// as required by `org.kde.StatusNotifierItem.IconPixmap`.
pub fn render_ring_pixmap(pct: Option<f64>, level: Level, fresh: FreshState, size: i32) -> (i32, i32, Vec<u8>) {
    let mut surf = ImageSurface::create(Format::ARgb32, size, size).expect("cairo surface");
    {
        let cr = Context::new(&surf).expect("cairo context");
        let s = size as f64;
        let stale = fresh == FreshState::Stale;
        let lw = (s * 0.14).max(2.2);
        let c = s / 2.0;
        let r = s / 2.0 - lw / 2.0 - s * 0.05;

        // Track ring
        cr.new_sub_path();
        cr.arc(c, c, r, 0.0, TAU);
        if stale {
            cr.set_source_rgba(0.60, 0.62, 0.66, 0.40);
        } else {
            cr.set_source_rgba(0.75, 0.78, 0.84, 0.32);
        }
        cr.set_line_width(lw);
        let _ = cr.stroke();

        // Active arc from 12 o'clock clockwise
        if let Some(p) = pct
            && p > 0.0
        {
            let frac = (p.clamp(0.0, 100.0)) / 100.0;
            cr.new_sub_path();
            if frac >= 0.999 {
                cr.arc(c, c, r, 0.0, TAU);
            } else {
                cr.arc(c, c, r, -FRAC_PI_2, -FRAC_PI_2 + frac * TAU);
            }
            let (cr_r, cr_g, cr_b) = if stale {
                (0.58, 0.60, 0.65)
            } else {
                match level {
                    Level::Ok => (0.31, 0.86, 0.69),   // vibrant teal-emerald
                    Level::Warn => (0.96, 0.62, 0.04), // amber
                    Level::Crit => (0.94, 0.27, 0.27), // red
                }
            };
            cr.set_source_rgba(cr_r, cr_g, cr_b, 1.0);
            cr.set_line_width(lw);
            cr.set_line_cap(LineCap::Round);
            let _ = cr.stroke();
        }

        // Amber dot in top-right when stale
        if stale {
            let dr = (s * 0.17).max(2.6);
            let dx = s - dr - s * 0.04;
            let dy = dr + s * 0.04;
            // Subtle dark halo so the dot separates cleanly from the ring
            cr.new_sub_path();
            cr.arc(dx, dy, dr + 1.0, 0.0, TAU);
            cr.set_source_rgba(0.08, 0.09, 0.12, 0.85);
            let _ = cr.fill();

            cr.new_sub_path();
            cr.arc(dx, dy, dr, 0.0, TAU);
            cr.set_source_rgba(0.96, 0.62, 0.04, 1.0);
            let _ = cr.fill();
        }
    }
    surf.flush();
    let stride = surf.stride() as usize;
    let data = surf.data().expect("surface data");
    let mut argb = Vec::with_capacity((size * size * 4) as usize);
    // Cairo Format::ARgb32 on little-endian x86_64/arm64 stores BGRA (premultiplied) in memory.
    // StatusNotifierItem IconPixmap expects network-byte-order ARGB32 (big-endian: A, R, G, B)
    // with straight alpha. Premultiplied colors make KDE draw the half-transparent track almost
    // invisible on a dark panel.
    let straight = |c: u8, a: u8| match a {
        0 => 0,
        _ => ((c as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8,
    };
    for y in 0..size as usize {
        let row = &data[y * stride..y * stride + (size as usize) * 4];
        for px in row.chunks_exact(4) {
            let (b, g, r, a) = (px[0], px[1], px[2], px[3]);
            argb.push(a);
            argb.push(straight(r, a));
            argb.push(straight(g, a));
            argb.push(straight(b, a));
        }
    }
    (size, size, argb)
}

/// Top-bar text shown next to the ring icon (via `XAyatanaLabel`).
pub fn bar_label(m: &Model, show_weekly: bool) -> String {
    if let Some(five) = m.rows.iter().find(|r| r.key == "five_hour") {
        let s = five.pct_text();
        if show_weekly
            && let Some(wk) = m.rows.iter().find(|r| r.key == "seven_day")
        {
            return format!("{s} · {}", wk.pct_text());
        }
        return s;
    }
    match m.status.as_str() {
        "setup" => "Set up".into(),
        "signin" => "Sign in".into(),
        "expired" => "Expired".into(),
        "loading" => "…".into(),
        _ => "!".into(),
    }
}

/// Tooltip title + body for desktops that render SNI tooltips (KDE Plasma, XFCE, Waybar).
pub fn tooltip(m: &Model) -> (String, String) {
    let title = match m.rows.first() {
        Some(r) => format!("Claudial · Session {}", r.pct_text()),
        None => "Claudial".into(),
    };
    let mut lines = Vec::new();
    for r in m.rows.iter().take(2) {
        if r.reset_card.is_empty() {
            lines.push(format!("{}: {}", r.title, r.pct_text()));
        } else {
            lines.push(format!("{}: {} ({})", r.title, r.pct_text(), r.reset_card));
        }
    }
    match m.fresh.state {
        FreshState::Stale => lines.push(format!("{} · {}", m.fresh.reason, m.fresh.label)),
        FreshState::Fresh => lines.push(m.fresh.label.clone()),
        FreshState::None => match m.status.as_str() {
            "setup" => lines.push("Set up Claude Code (claude → /login)".into()),
            "signin" if m.error == crate::data::fetch::SIGNIN_ENDED => {
                lines.push("Claude Code's sign-in ended (claude → /login)".into())
            }
            "signin" => lines.push("Sign in to Claude Code (claude → /login)".into()),
            "expired" => lines.push("Sign-in expired · run claude".into()),
            "loading" => lines.push("Loading…".into()),
            _ => lines.push(if m.error.is_empty() {
                "Can't reach Anthropic".into()
            } else {
                m.error.clone()
            }),
        },
    }
    (title, lines.join("\n"))
}

pub fn build_tray_state(m: &Model, show_weekly: bool, card_open: bool, visible: bool) -> TrayState {
    let five = m.rows.iter().find(|r| r.key == "five_hour");
    let pct = five.and_then(|r| r.pct_i.map(|_| r.pct));
    let lv = five.map(|r| r.level).unwrap_or(Level::Ok);
    let pixmaps = vec![
        render_ring_pixmap(pct, lv, m.fresh.state, 22),
        render_ring_pixmap(pct, lv, m.fresh.state, 44),
    ];
    let label = bar_label(m, show_weekly);
    let (tooltip_title, tooltip_body) = tooltip(m);
    TrayState {
        pixmaps,
        label,
        tooltip_title,
        tooltip_body,
        card_open,
        visible,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Fresh, Row};

    fn model_with(status: &str, pct: Option<f64>, wk_pct: Option<f64>, stale: bool) -> Model {
        let mut rows = Vec::new();
        if let Some(p) = pct {
            rows.push(Row {
                key: "five_hour".into(),
                title: "Session".into(),
                sub: "5h".into(),
                short: "5h".into(),
                pct: p,
                pct_i: Some(p.round() as i64),
                level: crate::model::level(p),
                pending: false,
                reset_short: "2h".into(),
                reset_card: "Resets in 2h 0m".into(),
                prev_peak: None,
            });
        }
        if let Some(w) = wk_pct {
            rows.push(Row {
                key: "seven_day".into(),
                title: "Weekly".into(),
                sub: "All models".into(),
                short: "Wk".into(),
                pct: w,
                pct_i: Some(w.round() as i64),
                level: crate::model::level(w),
                pending: false,
                reset_short: "Sun".into(),
                reset_card: "Resets Sun 10:00 PM".into(),
                prev_peak: None,
            });
        }
        Model {
            status: status.into(),
            error: String::new(),
            plan: Some("Pro".into()),
            rows,
            fresh: Fresh {
                state: if pct.is_none() {
                    FreshState::None
                } else if stale {
                    FreshState::Stale
                } else {
                    FreshState::Fresh
                },
                label: "Updated just now".into(),
                reason: if stale { "Offline".into() } else { String::new() },
            },
            forecast: None,
            timeline: None,
            verdict: None,
            eta: None,
            interval_label: "2 min".into(),
        }
    }

    #[test]
    fn bar_label_covers_session_weekly_and_empty_states() {
        let m = model_with("ok", Some(52.0), Some(22.0), false);
        assert_eq!(bar_label(&m, false), "52%");
        assert_eq!(bar_label(&m, true), "52% · 22%");
        assert_eq!(bar_label(&model_with("setup", None, None, false), false), "Set up");
        assert_eq!(bar_label(&model_with("signin", None, None, false), false), "Sign in");
        assert_eq!(bar_label(&model_with("expired", None, None, false), false), "Expired");
    }

    #[test]
    fn ring_pixmap_dimensions_and_argb_length() {
        // Without a percentage only the translucent track is drawn: 32% of a light gray.
        let (w, _, track) = render_ring_pixmap(None, Level::Ok, FreshState::None, 44);
        let solid = (0..w).map(|x| &track[((22 * w + x) * 4) as usize..][..4]).max_by_key(|p| p[0]).unwrap();
        for (got, want) in solid.iter().zip([82i32, 191, 199, 214]) {
            assert!((*got as i32 - want).abs() <= 3, "track pixel {solid:?} is not straight alpha");
        }

        let (w, h, bytes) = render_ring_pixmap(Some(80.0), Level::Warn, FreshState::Fresh, 22);
        assert_eq!((w, h, bytes.len()), (22, 22, 22 * 22 * 4));
        assert!(bytes.iter().any(|&b| b != 0));
    }
}
