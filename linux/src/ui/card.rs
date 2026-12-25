//! Details card: header, limits (rings or bars), pace forecast, 5-hour timeline,
//! Claude Code activity, footer with refresh button, and settings panel.
//! 360 logical px wide; height fits content.

use super::anim::{Tween, pulse};
use super::canvas::{Align, Brush, Canvas, measure_wrapped_height};
use super::card_extra::{self, CardCtx};
use super::theme::Theme;
use crate::model::{FcLevel, FreshState, Level, Model, Row};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::time::Instant;

pub const CARD_W: f32 = 360.0;
pub(crate) const PAD_X: f32 = 20.0;
const PAD_TOP: f32 = 18.0;
const PAD_BOTTOM: f32 = 14.0;
pub(crate) const CW: f32 = CARD_W - 2.0 * PAD_X; // 320
const BARS_ROW: f32 = 76.0;
const RINGS_H: f32 = 179.0;
const TL_W: f32 = 320.0;
const TL_H: f32 = 96.0;
const TL_TOP: f32 = 8.0;
const TL_BOT: f32 = 74.0;
const CARD_RADIUS: f32 = 16.0;

const W500: u32 = 500;
const W600: u32 = 600;
const W650: u32 = 650;
const W700: u32 = 700;
const W800: u32 = 800;

#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    View,
    Gear,
    WeekPrev,
    WeekNext,
    Cell(usize, usize),
    Set(&'static str, Value),
    Done,
    Folder,
    Quit,
    StatsTip,
    PeakTip,
    StaleTip,
    Refresh,
    Retry,
    Guide,
}

type HitRect = ((f32, f32, f32, f32), Hit);

pub struct CardView {
    pub view: String, // "bars" | "rings"
    pub settings_open: bool,
    pub compact: bool,
    pub snapshot: bool,
    pub hm_week: Cell<usize>,
    pub hover: RefCell<Option<Hit>>,
    pub cursor: Cell<Option<(f32, f32)>>,
    hits: RefCell<Vec<HitRect>>,
    arcs: Vec<Tween>,
    counts: Vec<Tween>,
    line: Tween,
    t0: Instant,
}

/// First-run and problem screens (no numbers to show). Never asks for a password or token.
pub fn empty_text(status: &str, error: &str) -> (&'static str, String) {
    const DESKTOP: &str = "Signing in to the Claude desktop app isn't enough: the widget uses Claude Code's sign-in.";
    match status {
        "setup" => (
            "Set up Claude Code first",
            format!(
                "The widget reads your limits through Claude Code, Anthropic's command-line tool.\n\
                 1. Install Claude Code (see Setup guide).\n\
                 2. In a terminal, run claude and type /login.\n\
                 3. Your limits appear here within seconds.\n{DESKTOP}"
            ),
        ),
        "signin" if error == crate::data::fetch::SIGNIN_ENDED => (
            "Your Claude Code sign-in ended",
            "Claude Code signed you out (its sign-ins end after a while). The widget is fine.\n\
             1. Open a terminal and run claude.\n\
             2. Type /login and finish in your browser.\n\
             3. Your limits appear here within seconds, no restart needed."
                .into(),
        ),
        "signin" => (
            "Sign in to Claude Code",
            format!(
                "1. Open a terminal and run claude.\n\
                 2. Type /login and finish in your browser.\n\
                 3. Your limits appear here within seconds, no restart needed.\n{DESKTOP}"
            ),
        ),
        "expired" => (
            "Your sign-in expired",
            "Run claude in a terminal: it renews the sign-in, and the widget picks it up by itself. If it asks, type /login."
                .into(),
        ),
        "loading" => ("Loading…", String::new()),
        "error" if error == crate::data::fetch::NO_CURL => (
            "Claudial needs curl",
            "Claudial uses curl, a small system tool, to fetch your limits, and it isn't installed.\n\
             1. Install curl. On Ubuntu or Debian, run sudo apt install curl in a terminal.\n\
             2. Your limits appear here within two minutes, no restart needed."
                .into(),
        ),
        _ => ("Can't reach Anthropic", error.to_string()),
    }
}

pub fn empty_buttons(status: &str) -> &'static [(&'static str, Hit)] {
    match status {
        "setup" | "signin" | "expired" => &[("Check again", Hit::Retry), ("Setup guide", Hit::Guide)],
        "loading" => &[],
        _ => &[("Check again", Hit::Retry)],
    }
}
const EMPTY_BTN_H: f32 = 33.0;

impl CardView {
    pub fn new() -> CardView {
        CardView {
            view: "rings".into(),
            settings_open: false,
            compact: false,
            snapshot: false,
            hm_week: Cell::new(0),
            hover: RefCell::new(None),
            cursor: Cell::new(None),
            hits: RefCell::new(Vec::new()),
            arcs: Vec::new(),
            counts: Vec::new(),
            line: Tween::new(1200),
            t0: Instant::now(),
        }
    }

    pub(crate) fn add_hit(&self, r: (f32, f32, f32, f32), h: Hit) {
        self.hits.borrow_mut().push((r, h));
    }

    pub fn hit_at(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits
            .borrow()
            .iter()
            .rev()
            .find(|((rx, ry, rw, rh), _)| x >= *rx && x < rx + rw && y >= *ry && y < ry + rh)
            .map(|(_, h)| h.clone())
    }

    pub fn sync(&mut self, m: &Model) {
        let n = m.rows.len();
        while self.arcs.len() < n {
            self.arcs.push(Tween::new(1100));
            self.counts.push(Tween::new(900));
        }
        for (i, r) in m.rows.iter().enumerate() {
            let is_bar = self.view == "bars" || (r.key != "five_hour" && r.key != "seven_day");
            let frac = if is_bar {
                (r.pct.clamp(0.0, 100.0).max(2.0) / 100.0) as f32
            } else {
                (r.pct.clamp(0.0, 100.0) / 100.0) as f32
            };
            if self.snapshot {
                self.arcs[i].snap(frac);
                self.counts[i].snap(r.pct_i.unwrap_or(0) as f32);
            } else {
                self.arcs[i].set(frac, false);
                self.counts[i].set(r.pct_i.unwrap_or(0) as f32, false);
            }
        }
        if self.snapshot {
            self.line.snap(1.0);
        } else {
            self.line.set(1.0, false);
        }
    }

    pub fn replay(&mut self, m: &Model) {
        self.sync(m);
        if self.snapshot {
            return;
        }
        for t in self.arcs.iter_mut().chain(self.counts.iter_mut()) {
            t.replay_from(0.0);
        }
        self.line.replay_from(0.0);
        self.t0 = Instant::now();
    }

    pub fn animating(&self, m: &Model) -> bool {
        if self.snapshot || self.settings_open {
            return false;
        }
        let pulse = self.view == "rings"
            && m.fresh.state != FreshState::Stale
            && m.rows.iter().take(2).any(|r| r.pct >= 90.0);
        pulse
            || self.line.running()
            || self.arcs.iter().chain(self.counts.iter()).any(Tween::running)
    }

    fn limits_h(&self, m: &Model) -> f32 {
        if m.rows.is_empty() {
            let (_, s) = empty_text(&m.status, &m.error);
            let sh = if s.is_empty() {
                0.0
            } else {
                4.0 + measure_wrapped_height(&s, 12.5, 400, CW, 18.75)
            };
            let bh = if empty_buttons(&m.status).is_empty() {
                0.0
            } else {
                12.0 + EMPTY_BTN_H
            };
            return 6.0 + 19.0 + sh + bh + 2.0;
        }
        if self.view == "bars" {
            BARS_ROW * m.rows.len() as f32
        } else {
            let extra = m
                .rows
                .iter()
                .filter(|r| r.key != "five_hour" && r.key != "seven_day")
                .count();
            if extra == 0 {
                RINGS_H
            } else {
                RINGS_H + 8.0 + BARS_ROW * extra as f32
            }
        }
    }

    pub fn height(&self, m: &Model, ctx: &CardCtx<'_>) -> f32 {
        if self.settings_open {
            return PAD_TOP + 30.0 + 14.0 + card_extra::settings_h(ctx.plain_demo) + PAD_BOTTOM;
        }
        let mut y = PAD_TOP + 30.0 + 14.0 + self.limits_h(m);
        if m.forecast.is_some() {
            y += 12.0 + 18.0;
        }
        if m.timeline.is_some() {
            y += 16.0 + 15.0 + 6.0 + TL_H;
        }
        if !self.compact {
            y += card_extra::activity_h(ctx.stats);
        }
        y + 14.0 + 18.0 + PAD_BOTTOM
    }

    pub fn draw(&self, c: &mut Canvas<'_>, t: &Theme, m: &Model, ctx: &CardCtx<'_>) {
        self.hits.borrow_mut().clear();
        let h = self.height(m, ctx);

        // Clip everything to the rounded card shape
        let _ = c.cr.save();
        c.rounded_rect_path(0.0, 0.0, CARD_W, h, CARD_RADIUS);
        c.cr.clip();

        // Frosted-glass-style background: body base + 155° gradient + top-left radial sheen
        c.fill_rect(0.0, 0.0, CARD_W, h, CARD_RADIUS, t.body);
        let (dx, dy) = (155f32.to_radians().sin(), -155f32.to_radians().cos());
        let len = (CARD_W * dx).abs() + (h * dy).abs();
        let (cx, cy) = (CARD_W / 2.0, h / 2.0);
        let bg = c.linear(
            cx - dx * len / 2.0,
            cy - dy * len / 2.0,
            cx + dx * len / 2.0,
            cy + dy * len / 2.0,
            &[(0.0, t.tint_a), (1.0, t.tint_b)],
        );
        c.fill_rect_brush(0.0, 0.0, CARD_W, h, 0.0, &bg);
        let sheen = c.radial(
            0.15 * CARD_W,
            -0.1 * h,
            1.2 * CARD_W,
            0.6 * h,
            &[(0.0, t.sheen), (0.6, t.sheen.alpha(0.0))],
        );
        c.fill_rect_brush(0.0, 0.0, CARD_W, h, 0.0, &sheen);

        let mut y = PAD_TOP;
        self.draw_header(c, t, m, ctx, y);
        y += 30.0 + 14.0;
        if self.settings_open {
            self.draw_settings(c, t, ctx, y);
        } else {
            let stale = m.fresh.state == FreshState::Stale;
            c.alpha = if stale { 0.5 } else { 1.0 };
            if m.rows.is_empty() {
                self.draw_empty(c, t, m, y);
            } else if self.view == "bars" {
                for (i, r) in m.rows.iter().enumerate() {
                    self.draw_bar_row(c, t, r, i, y + i as f32 * BARS_ROW, stale);
                }
            } else {
                let main_idx: Vec<usize> = m
                    .rows
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.key == "five_hour" || r.key == "seven_day")
                    .map(|(i, _)| i)
                    .collect();
                self.draw_rings(c, t, &m.rows, &main_idx, y, stale);
                let extra_idx: Vec<usize> = m
                    .rows
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.key != "five_hour" && r.key != "seven_day")
                    .map(|(i, _)| i)
                    .collect();
                for (k, &i) in extra_idx.iter().enumerate() {
                    self.draw_bar_row(c, t, &m.rows[i], i, y + RINGS_H + 8.0 + k as f32 * BARS_ROW, stale);
                }
            }
            c.alpha = 1.0;
            y += self.limits_h(m);
            if let Some(f) = &m.forecast {
                y += 12.0;
                self.draw_forecast(c, t, &f.text, f.level, y);
                y += 18.0;
            }
            if m.timeline.is_some() {
                y += 16.0;
                self.draw_timeline(c, t, m, y);
                y += 15.0 + 6.0 + TL_H;
            }
            if !self.compact {
                self.draw_activity(c, t, ctx, y);
                y += card_extra::activity_h(ctx.stats);
            }
            y += 14.0;
            self.draw_footer(c, t, m, y);
            self.draw_cell_tip(c, ctx, h);
        }

        // Crisp 1px rounded glass rim
        c.stroke_rect(0.5, 0.5, CARD_W - 1.0, h - 1.0, CARD_RADIUS - 0.5, 1.0, t.border);
        let _ = c.cr.restore();
    }

    // header
    fn draw_header(&self, c: &Canvas<'_>, t: &Theme, m: &Model, ctx: &CardCtx<'_>, y: f32) {
        spark(c, t, PAD_X, y + 5.0, 20.0);
        let tx = PAD_X + 20.0 + 9.0;
        let fg = c.solid(t.fg);
        let tw = c.text("Claudial", 16.5, W700, tx, y, 160.0, 30.0, Align::Left, &fg);
        let mut chip_x = tx + tw + 9.0;
        if let Some(plan) = &m.plan {
            let pw = c.text_width(plan, 11.0, W600).ceil() + 16.0;
            let ch = 18.5;
            c.fill_rect(chip_x, y + (30.0 - ch) / 2.0, pw, ch, ch / 2.0, t.chip);
            c.text(plan, 11.0, W600, chip_x, y, pw, 30.0, Align::Center, &c.solid(t.sub));
            chip_x += pw + 6.0;
        }
        if ctx.demo && !self.snapshot && !ctx.plain_demo {
            let pw = c.text_width("Demo", 11.0, W600).ceil() + 16.0;
            let ch = 18.5;
            c.fill_rect(chip_x, y + (30.0 - ch) / 2.0, pw, ch, ch / 2.0, t.chip);
            c.text("Demo", 11.0, W600, chip_x, y, pw, 30.0, Align::Center, &c.solid(t.brand));
        }

        // gear (settings), rightmost
        let (gx, gy) = (CARD_W - PAD_X - 30.0, y);
        let ghover = self.hover.borrow().as_ref() == Some(&Hit::Gear) || self.settings_open;
        if ghover {
            c.fill_rect(gx, gy, 30.0, 30.0, 9.0, t.chip);
        }
        gear(c, gx + 15.0, gy + 15.0, &c.solid(if ghover { t.fg } else { t.sub }));
        self.add_hit((gx, gy, 30.0, 30.0), Hit::Gear);

        // view toggle, left of the gear
        let (bx, by, bw, bh) = (gx - 9.0 - 30.0, y, 30.0, 30.0);
        self.add_hit((bx, by, bw, bh), Hit::View);
        let vhover = self.hover.borrow().as_ref() == Some(&Hit::View);
        if vhover {
            c.fill_rect(bx, by, bw, bh, 9.0, t.chip);
        }
        let b = c.solid(if vhover { t.fg } else { t.sub });
        let k = 17.0 / 24.0;
        let (ox, oy) = (bx + (bw - 17.0) / 2.0, by + (bh - 17.0) / 2.0);
        let p = |px: f32, py: f32| (ox + px * k, oy + py * k);
        if self.view == "bars" {
            let (cx, cy) = p(12.0, 12.0);
            c.stroke_circle_brush(cx, cy, 8.0 * k, 2.2 * k, &b);
            c.arc(cx, cy, 8.0 * k, 0.25, 2.2 * k, &b);
        } else {
            for (y0, x1) in [(7.0, 20.0), (12.0, 15.0), (17.0, 18.0)] {
                let (a, ay) = p(4.0, y0);
                let (bx1, _) = p(x1, y0);
                c.line(a, ay, bx1, ay, 2.4 * k, &b);
            }
        }
    }

    fn draw_empty(&self, c: &Canvas<'_>, t: &Theme, m: &Model, y: f32) {
        let (title, sub) = empty_text(&m.status, &m.error);
        c.text(title, 14.0, W650, PAD_X, y + 6.0, CW, 19.0, Align::Left, &c.solid(t.fg));
        let mut by = y + 6.0 + 19.0;
        if !sub.is_empty() {
            c.text_wrapped(&sub, 12.5, 400, PAD_X, by + 4.0, CW, 18.75, &c.solid(t.sub));
            by += 4.0 + c.wrapped_height(&sub, 12.5, 400, CW, 18.75);
        }
        let btns = empty_buttons(&m.status);
        if btns.is_empty() {
            return;
        }
        by += 12.0;
        let n = btns.len() as f32;
        let bw = (CW - 8.0 * (n - 1.0)) / n;
        let fg = c.solid(t.fg);
        for (i, (label, hit)) in btns.iter().enumerate() {
            let x = PAD_X + i as f32 * (bw + 8.0);
            let hover = self.hover.borrow().as_ref() == Some(hit);
            c.fill_rect(x, by, bw, EMPTY_BTN_H, 10.0, if hover { t.track } else { t.chip });
            c.text(label, 12.5, W600, x, by, bw, EMPTY_BTN_H, Align::Center, &fg);
            self.add_hit((x, by, bw, EMPTY_BTN_H), hit.clone());
        }
    }

    // limits
    fn grad_or_sub(c: &Canvas<'_>, t: &Theme, lv: Level, x: f32, y: f32, w: f32, h: f32, stale: bool) -> Brush {
        if stale {
            return c.solid(t.sub);
        }
        let (c1, c2, _) = t.level(lv);
        c.linear(x, y + h * 0.2, x + w, y + h * 0.8, &[(0.0, c1), (1.0, c2)])
    }

    fn count_text(&self, r: &Row, i: usize) -> Option<String> {
        r.pct_i
            .map(|_| format!("{}", self.counts.get(i).map(|t| t.value().round() as i64).unwrap_or(0)))
    }

    fn draw_bar_row(&self, c: &Canvas<'_>, t: &Theme, r: &Row, i: usize, y: f32, stale: bool) {
        let (c1, c2, glow) = t.level(r.level);
        let ig = if stale {
            c.solid(t.sub)
        } else {
            c.linear(PAD_X, y + 2.0, PAD_X + 18.0, y + 20.0, &[(0.0, c1), (1.0, c2)])
        };
        row_icon(c, &r.key, PAD_X, y + 2.0, 18.0, &ig);
        let tx = PAD_X + 26.0 + 8.0;
        c.text(&r.title, 15.0, W700, tx, y, 180.0, 20.0, Align::Left, &c.solid(t.fg));
        let sub = c.solid(t.sub);
        let s = match r.prev_peak {
            Some(p) => format!("{} · last week {p}%", r.sub),
            None => r.sub.clone(),
        };
        let sw = c.text(&s, 11.5, 400, tx, y + 20.0, 200.0, 15.5, Align::Left, &sub);
        if r.prev_peak.is_some() {
            self.add_hit((tx, y + 20.0, sw, 15.5), Hit::PeakTip);
        }
        c.text(&r.reset_card, 11.0, 400, PAD_X, y + 29.0, CW, 14.6, Align::Right, &sub);

        let txt = match self.count_text(r, i) {
            Some(n) => format!("{n}%"),
            None => "—".to_string(),
        };
        let w = c.text_width(&txt, 26.0, W800).ceil() + 2.0;
        let b = Self::grad_or_sub(c, t, r.level, PAD_X + CW - w, y, w, 26.0, stale);
        c.text(&txt, 26.0, W800, PAD_X, y, CW, 26.0, Align::Right, &b);

        let by = y + 44.0 + 10.0;
        c.fill_rect(PAD_X, by, CW, 8.0, 4.0, t.track);
        if r.pct_i.is_some() {
            let fw = CW * self.arcs.get(i).map(Tween::value).unwrap_or(0.0).clamp(0.0, 1.0);
            if stale {
                c.fill_rect(PAD_X, by, fw, 8.0, 4.0, t.faint);
            } else {
                c.fill_rect(PAD_X - 2.0, by - 2.0, fw + 4.0, 12.0, 6.0, glow.alpha(0.20));
                let gb = c.linear(PAD_X, 0.0, PAD_X + fw.max(1.0), 0.0, &[(0.0, c1), (1.0, c2)]);
                c.fill_rect_brush(PAD_X, by, fw, 8.0, 4.0, &gb);
            }
        }
    }

    fn draw_rings(&self, c: &mut Canvas<'_>, t: &Theme, rows: &[Row], indices: &[usize], y: f32, stale: bool) {
        let n = indices.len().max(1) as f32;
        let margin = ((CW - n * 140.0) / n / 2.0).max(0.0);
        let base = c.alpha;
        for (slot, &i) in indices.iter().enumerate() {
            let r = &rows[i];
            let x = PAD_X + margin + slot as f32 * (140.0 + 2.0 * margin);
            let (cx, cy) = (x + 70.0, y + 60.0);
            let (c1, c2, glow) = t.level(r.level);
            c.alpha = if r.pct >= 90.0 && !stale && !self.snapshot {
                base * pulse(self.t0)
            } else {
                base
            };
            c.stroke_circle(cx, cy, 51.0, 11.0, t.track);
            if r.pct_i.is_some() {
                let frac = self.arcs.get(i).map(Tween::value).unwrap_or(0.0);
                if stale {
                    c.arc(cx, cy, 51.0, frac, 11.0, &c.solid(t.faint));
                } else {
                    c.arc(cx, cy, 51.0, frac, 17.0, &c.solid(glow.alpha(0.28)));
                    let gb = c.linear(cx - 60.0, cy - 60.0, cx + 60.0, cy + 60.0, &[(0.0, c1), (1.0, c2)]);
                    c.arc(cx, cy, 51.0, frac, 11.0, &gb);
                }
            }
            c.alpha = base;
            match self.count_text(r, i) {
                Some(nstr) => c.ring_pct_text(&nstr, x, y, 140.0, 120.0, t.fg),
                None => {
                    c.text("—", 27.0, W700, x, y, 140.0, 120.0, Align::Center, &c.solid(t.fg));
                }
            }
            c.text(&r.title, 14.0, W650, x, y + 128.0, 140.0, 19.0, Align::Center, &c.solid(t.fg));
            c.text(&r.reset_card, 11.5, 400, x, y + 149.0, 140.0, 15.0, Align::Center, &c.solid(t.sub));
            if let Some(p) = r.prev_peak {
                c.text(
                    &format!("Last week peaked at {p}%"),
                    11.0,
                    400,
                    x,
                    y + 165.0,
                    140.0,
                    13.0,
                    Align::Center,
                    &c.solid(t.faint),
                );
                self.add_hit((x, y + 165.0, 140.0, 13.0), Hit::PeakTip);
            }
        }
    }

    // forecast
    fn draw_forecast(&self, c: &Canvas<'_>, t: &Theme, text: &str, lv: FcLevel, y: f32) {
        let muted = lv == FcLevel::Muted;
        let level = match lv {
            FcLevel::Warn => Level::Warn,
            FcLevel::Crit => Level::Crit,
            _ => Level::Ok,
        };
        let (c1, c2, glow) = t.level(level);
        let (dx, dy) = (PAD_X + 3.5, y + 9.0);
        if muted {
            c.fill_circle(dx, dy, 3.5, t.faint);
        } else {
            c.fill_circle(dx, dy, 6.0, glow.alpha(0.30));
            c.fill_circle(dx, dy, 3.5, c2);
        }
        let tx = PAD_X + 14.0;
        let weight = if muted { W500 } else { W600 };
        let tw = c.text_width(text, 12.5, weight).ceil() + 2.0;
        let b = if muted {
            c.solid(t.sub)
        } else {
            c.linear(tx, y, tx + tw, y + 18.0, &[(0.0, c1), (1.0, c2)])
        };
        c.text(text, 12.5, weight, tx, y, CW - 14.0, 18.0, Align::Left, &b);
    }

    // timeline
    fn draw_timeline(&self, c: &Canvas<'_>, t: &Theme, m: &Model, y: f32) {
        let Some(tl) = &m.timeline else { return };
        let faint = c.solid(t.faint);
        let sub = c.solid(t.sub);
        c.text("5-HOUR WINDOW", 11.0, W600, PAD_X, y, 200.0, 15.0, Align::Left, &faint);

        let items: Vec<(&str, bool)> = if tl.proj.is_some() {
            vec![("Actual", false), ("Projected", true)]
        } else {
            vec![("Actual", false)]
        };
        let widths: Vec<f32> = items.iter().map(|(s, _)| c.text_width(s, 11.0, 400).ceil()).collect();
        let total: f32 = widths.iter().map(|w| 10.0 + 14.0 + 5.0 + w).sum();
        let mut lx = PAD_X + CW - total;
        for ((label, dashed), w) in items.iter().zip(widths) {
            lx += 10.0;
            let ly = y + 8.0;
            if *dashed {
                c.line_styled(lx, ly, lx + 14.0, ly, 1.5, &sub, Some(&[3.0, 2.0]));
            } else {
                c.line_styled(lx, ly, lx + 14.0, ly, 2.5, &c.solid(t.ok.1), None);
            }
            lx += 14.0 + 5.0;
            c.text(label, 11.0, 400, lx, y, w + 2.0, 15.0, Align::Left, &sub);
            lx += w;
        }

        let ox = PAD_X;
        let oy = y + 15.0 + 6.0;
        let fresh = m.fresh.state == FreshState::Fresh;
        let (c1, c2, glow) = t.level(tl.level);
        let xf = |x: f64| ox + x as f32 * TL_W;
        let yf = |p: f64| oy + TL_BOT - (TL_BOT - TL_TOP) * (p.min(100.0) as f32) / 100.0;

        let lb = c.solid(t.line);
        for x in [0.2, 0.4, 0.6, 0.8] {
            c.line_styled(xf(x), oy + TL_TOP, xf(x), oy + TL_BOT, 1.0, &lb, None);
        }
        c.line_styled(ox, oy + TL_TOP, ox + TL_W, oy + TL_TOP, 1.0, &faint, Some(&[2.0, 4.0]));
        c.text("100%", 10.0, 400, ox, oy + TL_TOP - 12.0, TL_W, 13.0, Align::Right, &faint);

        let pts: Vec<(f32, f32)> = tl.points.iter().map(|(x, p)| (xf(*x), yf(*p))).collect();
        if pts.len() >= 2 {
            let mut area = pts.clone();
            area.push((pts[pts.len() - 1].0, oy + TL_BOT));
            area.push((ox, oy + TL_BOT));
            let fill = c.linear(
                0.0,
                oy + TL_TOP,
                0.0,
                oy + TL_BOT,
                &[(0.0, c1.alpha(0.35)), (1.0, c1.alpha(0.0))],
            );
            c.fill_polygon(&area, &fill);

            let shown = partial(&pts, self.line.value().clamp(0.0, 1.0));
            c.polyline(&shown, 7.0, &c.solid(glow.alpha(0.22)));
            let line_b = c.linear(ox, 0.0, ox + TL_W, 0.0, &[(0.0, c1), (1.0, c2)]);
            c.polyline(&shown, 2.6, &line_b);
        }

        let (lx, ly, nx) = (xf(tl.last_x), yf(tl.now_pct), xf(tl.now_x));
        if let Some(p) = tl.proj {
            c.line_styled(lx, ly, xf(p.0), yf(p.1), 1.6, &sub, Some(&[3.0, 4.0]));
            if tl.hit {
                c.stroke_circle_brush(xf(p.0), yf(100.0), 3.5, 1.4, &sub);
            }
        }
        if nx - lx > 3.0 {
            c.line_styled(nx, oy + TL_TOP, nx, oy + TL_BOT, 1.0, &faint, Some(&[1.0, 3.0]));
        }

        // Last-fetch dot + soft halo
        if fresh {
            c.fill_circle(lx, ly, 7.5, glow.alpha(0.28));
            c.fill_circle(lx, ly, 3.5, c2);
        } else {
            c.fill_circle(lx, ly, 3.5, t.faint);
        }

        let ly2 = oy + TL_BOT + 6.0;
        if nx - ox > 70.0 {
            c.text(&tl.start_label, 10.0, 400, ox, ly2, 100.0, 13.0, Align::Left, &faint);
        }
        if nx < ox + TL_W - 70.0 {
            c.text(&tl.end_label, 10.0, 400, ox + TL_W - 100.0, ly2, 100.0, 13.0, Align::Right, &faint);
        }
        let cxn = nx.clamp(ox + 14.0, ox + TL_W - 14.0);
        c.text("now", 10.0, 400, cxn - 30.0, ly2, 60.0, 13.0, Align::Center, &sub);
    }

    // footer
    fn draw_footer(&self, c: &Canvas<'_>, t: &Theme, m: &Model, y: f32) {
        let stale = m.fresh.state == FreshState::Stale;
        let ivl = format!("every {}", m.interval_label);
        let ivw = c.text_width(&ivl, 11.0, 400).ceil() + 1.0;

        // Right side: [dot] every 2 min
        let ivx = PAD_X + CW - ivw;
        c.text(&ivl, 11.0, 400, ivx, y, ivw, 18.0, Align::Right, &c.solid(t.sub));

        let dx = ivx - 9.0;
        let (dot, glow) = if m.fresh.state == FreshState::Fresh {
            (t.ok.1, t.ok.2)
        } else {
            (t.warn.1, t.warn.2)
        };
        c.fill_circle(dx, y + 9.0, 5.5, glow.alpha(0.35));
        c.fill_circle(dx, y + 9.0, 3.0, dot);

        // Left side: freshness label + circular ↻ button (matching macOS layout)
        let max_lw = (dx - 12.0 - 24.0 - PAD_X).max(40.0);
        let (txt, col) = if stale {
            (format!("{} · {}", m.fresh.label, m.fresh.reason), t.warn.1)
        } else {
            (m.fresh.label.clone(), t.sub)
        };
        let w = c.text(&txt, 11.0, 400, PAD_X, y, max_lw, 18.0, Align::Left, &c.solid(col)).min(max_lw);
        if stale {
            self.add_hit((PAD_X, y, w, 18.0), Hit::StaleTip);
        }

        let rbx = PAD_X + w + if w > 0.0 { 6.0 } else { 0.0 };
        let rhover = self.hover.borrow().as_ref() == Some(&Hit::Refresh);
        c.fill_circle(rbx + 9.0, y + 9.0, 9.0, if rhover { t.track } else { t.chip });
        let rcol = if rhover { t.fg } else { t.sub };
        c.text("↻", 12.0, W600, rbx, y - 0.5, 18.0, 18.0, Align::Center, &c.solid(rcol));
        self.add_hit((rbx, y, 18.0, 18.0), Hit::Refresh);
    }
}

pub fn partial(pts: &[(f32, f32)], frac: f32) -> Vec<(f32, f32)> {
    if frac >= 0.999 || pts.len() < 2 {
        return pts.to_vec();
    }
    let seg = |a: (f32, f32), b: (f32, f32)| ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    let total: f32 = pts.windows(2).map(|w| seg(w[0], w[1])).sum();
    let mut left = total * frac.max(0.0);
    let mut out = vec![pts[0]];
    for w in pts.windows(2) {
        let l = seg(w[0], w[1]);
        if l >= left {
            let k = if l > 0.0 { left / l } else { 0.0 };
            out.push((w[0].0 + (w[1].0 - w[0].0) * k, w[0].1 + (w[1].1 - w[0].1) * k));
            return out;
        }
        left -= l;
        out.push(w[1]);
    }
    out
}

fn gear(c: &Canvas<'_>, cx: f32, cy: f32, b: &Brush) {
    c.stroke_circle_brush(cx, cy, 5.0, 1.7, b);
    c.stroke_circle_brush(cx, cy, 2.2, 1.6, b);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::TAU / 8.0;
        let (s, co) = (a.sin(), a.cos());
        c.line(cx + 5.6 * s, cy - 5.6 * co, cx + 7.8 * s, cy - 7.8 * co, 2.2, b);
    }
}

fn spark(c: &Canvas<'_>, t: &Theme, x: f32, y: f32, size: f32) {
    let k = size / 24.0;
    let b = c.solid(t.brand);
    for a in [0f32, 45.0, 90.0, 135.0] {
        let (s, co) = (a.to_radians().sin(), a.to_radians().cos());
        let (cx, cy) = (x + 12.0 * k, y + 12.0 * k);
        c.line(cx - 9.0 * k * s, cy + 9.0 * k * co, cx + 9.0 * k * s, cy - 9.0 * k * co, 2.6 * k, &b);
    }
}

fn row_icon(c: &Canvas<'_>, key: &str, x: f32, y: f32, size: f32, b: &Brush) {
    let k = size / 24.0;
    let p = |px: f32, py: f32| (x + px * k, y + py * k);
    match key {
        "five_hour" => {
            let (cx, cy) = p(12.0, 13.0);
            c.stroke_circle_brush(cx, cy, 8.0 * k, 2.2 * k, b);
            let (ax, ay) = p(12.0, 13.0);
            let (bx, by) = p(15.0, 10.0);
            c.line(ax, ay, bx, by, 2.2 * k, b);
            let (ax, ay) = p(9.0, 2.0);
            let (bx, by) = p(15.0, 2.0);
            c.line(ax, ay, bx, by, 2.2 * k, b);
        }
        "seven_day" => {
            for (rx, ry, rh) in [(4.0, 13.0, 7.0), (10.0, 9.0, 11.0), (16.0, 5.0, 15.0)] {
                let (px, py) = p(rx, ry);
                c.fill_rect_brush(px, py, 4.0 * k, rh * k, 1.0 * k, b);
            }
        }
        _ => {
            for (a, bb) in [((5.0, 19.0), (15.0, 9.0)), ((15.0, 3.0), (15.0, 9.0)), ((12.0, 6.0), (18.0, 6.0))] {
                let (ax, ay) = p(a.0, a.1);
                let (bx, by) = p(bb.0, bb.1);
                c.line(ax, ay, bx, by, 2.2 * k, b);
            }
        }
    }
}

pub fn needs_compact(height_dip: f32, avail_px: i32) -> bool {
    height_dip.ceil() as i32 > avail_px
}

#[cfg(test)]
mod tests {
    use super::{Hit, empty_buttons, empty_text, needs_compact, partial};

    #[test]
    fn first_run_screens() {
        assert_eq!(empty_text("setup", "").0, "Set up Claude Code first");
        assert!(empty_text("setup", "").1.contains("Install Claude Code"));
        assert_eq!(empty_text("signin", "").0, "Sign in to Claude Code");
        assert!(empty_text("signin", "").1.contains("/login"));
        let ended = empty_text("signin", crate::data::fetch::SIGNIN_ENDED);
        assert_eq!(ended.0, "Your Claude Code sign-in ended");
        assert!(ended.1.contains("/login"));
        assert_eq!(empty_text("expired", "Sign-in expired").0, "Your sign-in expired");
        assert_eq!(empty_text("error", "Offline"), ("Can't reach Anthropic", "Offline".to_string()));
        let no_curl = empty_text("error", crate::data::fetch::NO_CURL);
        assert_eq!(no_curl.0, "Claudial needs curl");
        assert!(no_curl.1.contains("sudo apt install curl"));
        for s in ["setup", "signin", "expired"] {
            let b: Vec<&Hit> = empty_buttons(s).iter().map(|(_, h)| h).collect();
            assert_eq!(b, [&Hit::Retry, &Hit::Guide], "{s}");
            let t = empty_text(s, "").1.to_lowercase();
            assert!(!t.contains("password") && !t.contains("token") && !t.contains("paste"), "{s}");
        }
        assert_eq!(empty_buttons("error").len(), 1);
        assert!(empty_buttons("loading").is_empty());
    }

    #[test]
    fn activity_is_labelled_as_this_pc_not_the_account() {
        use super::card_extra::{ACTIVITY_HEAD, ACTIVITY_NOTE, STATS_TIP};
        assert!(ACTIVITY_HEAD.contains("THIS PC"));
        assert!(ACTIVITY_NOTE.contains("estimate") && ACTIVITY_NOTE.contains("claude.ai"));
        assert!(STATS_TIP.contains("not Anthropic's figures") && STATS_TIP.contains("whole account"));
        for t in [ACTIVITY_HEAD, ACTIVITY_NOTE, STATS_TIP] {
            let t = t.to_lowercase();
            assert!(!t.contains("billing") && !t.contains("quota") && !t.contains("cost"), "{t}");
        }
    }

    #[test]
    fn compact_only_when_too_tall() {
        assert!(!needs_compact(690.0, 900));
        assert!(needs_compact(690.0, 620));
    }

    #[test]
    fn partial_line_by_length() {
        let pts = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)];
        assert_eq!(partial(&pts, 1.0).len(), 3);
        assert_eq!(partial(&pts, 0.5).last().copied(), Some((10.0, 0.0)));
        assert_eq!(partial(&pts, 0.25).last().copied(), Some((5.0, 0.0)));
    }
}
