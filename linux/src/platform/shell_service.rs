//! Session D-Bus service (`dev.claudial.Service`) consumed by the native GNOME Shell
//! top-bar extension (`claudial@aaadnan259.github.io`).
//!
//! Renders the exact same `CardView` via Cairo into a tmpfs BGRA buffer so GNOME Shell
//! displays our pixel-identical 360 px details card directly inside an anchored drop-down
//! popover beneath the top-bar ring, with single left-click open and zero UI drift.

use crate::config::{Store, data_dir};
use crate::data::fetch::LimitsFetcher;
use crate::data::history::History;
use crate::data::logs::{self, Stats};
use crate::data::now;
use crate::logf;
use crate::model::{FreshState, Level, Model, build_model};
use crate::platform::{self, autostart, install};
use crate::ui::canvas::Canvas;
use crate::ui::card::{CARD_W, CardView, Hit, needs_compact};
use crate::ui::card_extra::{CardCtx, PEAK_TIP, STALE_TIP, STATS_TIP};
use crate::ui::theme;
use crate::ui::tray_icon::bar_label;
use cairo::{Context, Format, ImageSurface};
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use zbus::object_server::SignalEmitter;

#[derive(Clone, Debug)]
pub enum ShellCmd {
    NotifyTopBar,
    NotifyCard,
    TogglePopover,
}

#[derive(Clone, Debug)]
pub enum ShellAction {
    ShellPresence(bool),
    Refresh,
    OpenFolder,
    Quit,
    StateMutated,
}

pub struct ShellEngine {
    pub store: Arc<Store>,
    pub history: Arc<History>,
    pub fetcher: Arc<LimitsFetcher>,
    pub stats: Arc<Mutex<Option<Stats>>>,
    pub sys_light: Arc<AtomicBool>,
    pub demo: bool,
    pub plain_demo: bool,
    pub card: CardView,
    pub model: Model,
    pub frame_path: PathBuf,
    pub cached_monitor_scale: f64,
    pub shell_active: bool,
    pub popover_open: bool,
    pub on_action: Box<dyn Fn(ShellAction) + Send>,
}

fn default_frame_path() -> PathBuf {
    if let Some(rt) = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(rt).join(format!("claudial-card-{}.bgra", std::process::id()));
    }
    let uid = unsafe { libc::geteuid() };
    PathBuf::from(format!("/tmp/claudial-{uid}-{}-card.bgra", std::process::id()))
}

impl ShellEngine {
    pub fn new(
        store: Arc<Store>,
        history: Arc<History>,
        fetcher: Arc<LimitsFetcher>,
        stats: Arc<Mutex<Option<Stats>>>,
        sys_light: Arc<AtomicBool>,
        demo: bool,
        plain_demo: bool,
        on_action: Box<dyn Fn(ShellAction) + Send>,
    ) -> ShellEngine {
        let mut card = CardView::new();
        if let Some(v) = store.state.lock().unwrap().get("view").and_then(Value::as_str)
            && matches!(v, "bars" | "rings")
        {
            card.view = v.to_string();
        }
        let interval = store.cfg_u64("limits_refresh_seconds").max(30) as f64;
        let snap = fetcher.snapshot();
        let model = build_model(&snap, &history, interval, now());
        card.sync(&model);
        ShellEngine {
            store,
            history,
            fetcher,
            stats,
            sys_light,
            demo,
            plain_demo,
            card,
            model,
            frame_path: default_frame_path(),
            cached_monitor_scale: crate::platform::portal::mutter_primary_scale().unwrap_or(1.0),
            shell_active: false,
            popover_open: false,
            on_action,
        }
    }

    fn is_light(&self) -> bool {
        match self.store.cfg_str("theme").as_str() {
            "light" => true,
            "dark" => false,
            _ => self.sys_light.load(Ordering::Relaxed),
        }
    }

    fn sign_in_label(&self) -> &'static str {
        if self.demo {
            return "demo data";
        }
        match self.model.status.as_str() {
            "setup" | "signin" => "not found",
            "expired" => "expired",
            "loading" => "checking…",
            _ => "credentials file",
        }
    }

    pub fn refresh_model(&mut self) {
        let snap = self.fetcher.snapshot();
        let interval = self.store.cfg_u64("limits_refresh_seconds").max(30) as f64;
        self.model = build_model(&snap, &self.history, interval, now());
        self.card.sync(&self.model);
    }

    fn render_frame(&mut self, scale: f64) -> (String, i32, i32, i32, i32, i32, bool) {
        // On GNOME Wayland with fractional scaling, St.ThemeContext.scale_factor stays integer 1
        // while the physical framebuffer scale is e.g. 1.333x or 1.5x. Render at exact physical
        // pixels (rounded to whole pixels to avoid 1px subpixel stretch blur).
        let scale = scale.max(self.cached_monitor_scale).clamp(1.0, 3.0);
        let cfg = self.store.cfg();
        let stats_g = self.stats.lock().unwrap().clone();
        let ctx = CardCtx {
            stats: stats_g.as_ref(),
            cfg: &cfg,
            autostart: autostart::is_enabled(),
            demo: self.demo,
            plain_demo: self.plain_demo,
            sign_in_label: self.sign_in_label(),
        };
        let w = CARD_W.ceil() as i32;
        let h = self.card.height(&self.model, &ctx).ceil() as i32;
        let pw = (w as f64 * scale).round().max(1.0) as i32;
        let ph = (h as f64 * scale).round().max(1.0) as i32;

        let Ok(mut surf) = ImageSurface::create(Format::ARgb32, pw, ph) else {
            return (String::new(), w, h, 0, 0, 0, false);
        };
        {
            let Ok(cr) = Context::new(&surf) else {
                return (String::new(), w, h, 0, 0, 0, false);
            };
            cr.scale(pw as f64 / w as f64, ph as f64 / h as f64);
            let t = if self.is_light() { theme::light() } else { theme::dark() };
            let mut canvas = Canvas::new(&cr);
            self.card.draw(&mut canvas, &t, &self.model, &ctx);
        }
        surf.flush();
        let stride = surf.stride();
        if let Ok(data) = surf.data() {
            let tmp = self.frame_path.with_extension("bgra.tmp");
            if std::fs::write(&tmp, &*data).is_ok() {
                let _ = std::fs::rename(&tmp, &self.frame_path);
            }
        }
        let anim = self.card.animating(&self.model);
        (self.frame_path.display().to_string(), w, h, pw, ph, stride, anim)
    }

    fn top_bar(&mut self) -> (String, f64, bool, u8, bool) {
        self.refresh_model();
        let show_weekly = self.store.cfg_bool("menu_bar_shows_weekly");
        let label = bar_label(&self.model, show_weekly);
        let five = self.model.rows.iter().find(|r| r.key == "five_hour");
        let pct_opt = five.and_then(|r| r.pct_i.map(|_| r.pct));
        let lv = match five.map(|r| r.level).unwrap_or(Level::Ok) {
            Level::Ok => 0u8,
            Level::Warn => 1u8,
            Level::Crit => 2u8,
        };
        let stale = self.model.fresh.state == FreshState::Stale;
        (label, pct_opt.unwrap_or(0.0), pct_opt.is_some(), lv, stale)
    }
}

struct ServiceIface {
    engine: Arc<Mutex<ShellEngine>>,
}

#[zbus::interface(name = "dev.claudial.Service")]
impl ServiceIface {
    fn register_shell(&self, active: bool) {
        let mut e = self.engine.lock().unwrap();
        if e.shell_active != active {
            e.shell_active = active;
            logf!("GNOME Shell extension {}", if active { "connected" } else { "disconnected" });
            (e.on_action)(ShellAction::ShellPresence(active));
        }
    }

    fn get_top_bar(&self) -> (String, f64, bool, u8, bool) {
        self.engine.lock().unwrap().top_bar()
    }

    fn open_card(&self, scale: f64, avail_h: i32) -> (String, i32, i32, i32, i32, i32, bool) {
        let mut e = self.engine.lock().unwrap();
        if let Some(ms) = crate::platform::portal::mutter_primary_scale() {
            e.cached_monitor_scale = ms;
        }
        e.popover_open = true;
        e.card.settings_open = false;
        e.card.hm_week.set(0);
        e.card.hover.replace(None);
        e.card.cursor.set(None);
        e.card.compact = needs_compact(690.0, avail_h);
        e.refresh_model();
        let m = e.model.clone();
        e.card.replay(&m);
        e.render_frame(scale)
    }

    fn render_card(&self, scale: f64) -> (String, i32, i32, i32, i32, i32, bool) {
        let mut e = self.engine.lock().unwrap();
        e.refresh_model();
        e.render_frame(scale)
    }

    fn hover_card(&self, x: f64, y: f64, scale: f64) -> (bool, String, i32, i32, i32, i32, i32, String, bool) {
        let mut e = self.engine.lock().unwrap();
        let (xf, yf) = (x as f32, y as f32);
        let hit = e.card.hit_at(xf, yf);
        let prev = e.card.hover.borrow().clone();
        let changed = hit != prev || matches!(hit, Some(Hit::Cell(..)));
        if changed {
            e.card.hover.replace(hit.clone());
            e.card.cursor.set(Some((xf, yf)));
        }
        let tip = match &hit {
            Some(Hit::StatsTip) => STATS_TIP,
            Some(Hit::PeakTip) => PEAK_TIP,
            Some(Hit::StaleTip) => STALE_TIP,
            Some(Hit::Refresh) => "Refresh now (Ctrl+R)",
            Some(Hit::View) => "Switch between rings and bars",
            Some(Hit::Gear) => "Settings",
            _ => "",
        }
        .to_string();
        let clickable = matches!(
            hit,
            Some(
                Hit::View
                    | Hit::Gear
                    | Hit::WeekPrev
                    | Hit::WeekNext
                    | Hit::Set(..)
                    | Hit::Done
                    | Hit::Folder
                    | Hit::Quit
                    | Hit::Refresh
                    | Hit::Retry
                    | Hit::Guide
            )
        );
        if changed {
            let (path, w, h, pw, ph, stride, _) = e.render_frame(scale);
            (true, path, w, h, pw, ph, stride, tip, clickable)
        } else {
            (false, String::new(), 0, 0, 0, 0, 0, tip, clickable)
        }
    }

    fn leave_card(&self, scale: f64) -> (bool, String, i32, i32, i32, i32, i32) {
        let mut e = self.engine.lock().unwrap();
        let had = e.card.hover.borrow().is_some();
        e.card.hover.replace(None);
        e.card.cursor.set(None);
        if had {
            let (path, w, h, pw, ph, stride, _) = e.render_frame(scale);
            (true, path, w, h, pw, ph, stride)
        } else {
            (false, String::new(), 0, 0, 0, 0, 0)
        }
    }

    fn click_card(&self, x: f64, y: f64, scale: f64) -> (String, String, i32, i32, i32, i32, i32, bool) {
        let mut e = self.engine.lock().unwrap();
        let hit = e.card.hit_at(x as f32, y as f32);
        let mut action = String::new();
        if let Some(hit) = hit {
            match hit {
                Hit::View => {
                    e.card.view = if e.card.view == "bars" { "rings".into() } else { "bars".into() };
                    e.card.settings_open = false;
                    let v = e.card.view.clone();
                    e.store.state.lock().unwrap().insert("view".into(), json!(v));
                    e.store.save_state();
                    let m = e.model.clone();
                    e.card.replay(&m);
                    (e.on_action)(ShellAction::StateMutated);
                }
                Hit::Gear => {
                    e.card.settings_open = !e.card.settings_open;
                }
                Hit::Done => {
                    e.card.settings_open = false;
                }
                Hit::WeekPrev => {
                    let cur = e.card.hm_week.get();
                    e.card.hm_week.set((cur + 1).min(logs::WEEKS - 1));
                }
                Hit::WeekNext => {
                    e.card.hm_week.set(e.card.hm_week.get().saturating_sub(1));
                }
                Hit::Refresh | Hit::Retry => {
                    (e.on_action)(ShellAction::Refresh);
                }
                Hit::Guide => {
                    platform::open_target(platform::SETUP_GUIDE_URL);
                    action = "close".into();
                }
                Hit::Folder => {
                    platform::open_folder(&data_dir());
                    action = "close".into();
                }
                Hit::Quit => {
                    (e.on_action)(ShellAction::Quit);
                    action = "quit".into();
                }
                Hit::Set(key, val) => {
                    if key == "autostart" {
                        let on = val.as_bool().unwrap_or(false);
                        if !e.demo {
                            let exec = install::preferred_exec_path();
                            let icon = install::icon_name_for(e.store.icon_theme());
                            if let Err(err) = autostart::set_enabled(on, &exec, icon) {
                                logf!("WARNING couldn't update autostart: {err}");
                            }
                        }
                    } else {
                        let mut ch = Map::new();
                        ch.insert(key.to_string(), val.clone());
                        e.store.update_cfg(&ch);
                        if key == "show_model_limits" || key == "limits_refresh_seconds" {
                            e.fetcher.refresh_now();
                        }
                        if key == "icon_theme" && !e.demo {
                            install::apply_app_icon(e.store.icon_theme());
                        }
                    }
                    e.refresh_model();
                    (e.on_action)(ShellAction::StateMutated);
                }
                Hit::Cell(..) | Hit::StatsTip | Hit::PeakTip | Hit::StaleTip => {}
            }
        }
        let (path, w, h, pw, ph, stride, anim) = e.render_frame(scale);
        (action, path, w, h, pw, ph, stride, anim)
    }

    fn close_card(&self) {
        let mut e = self.engine.lock().unwrap();
        e.popover_open = false;
        e.card.settings_open = false;
        e.card.hover.replace(None);
        e.card.cursor.set(None);
    }

    fn refresh(&self) {
        let e = self.engine.lock().unwrap();
        (e.on_action)(ShellAction::Refresh);
    }

    fn open_folder(&self) {
        let e = self.engine.lock().unwrap();
        (e.on_action)(ShellAction::OpenFolder);
    }

    fn quit(&self) {
        let e = self.engine.lock().unwrap();
        (e.on_action)(ShellAction::Quit);
    }

    #[zbus(signal)]
    async fn top_bar_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn card_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn toggle_popover(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

pub struct ShellHandle {
    tx: mpsc::Sender<ShellCmd>,
    engine: Arc<Mutex<ShellEngine>>,
}

impl ShellHandle {
    pub fn is_active(&self) -> bool {
        self.engine.lock().unwrap().shell_active
    }

    pub fn notify_top_bar(&self) {
        let _ = self.tx.send(ShellCmd::NotifyTopBar);
    }

    pub fn notify_card(&self) {
        if self.engine.lock().unwrap().popover_open {
            let _ = self.tx.send(ShellCmd::NotifyCard);
        }
    }

    pub fn toggle_popover(&self) {
        let _ = self.tx.send(ShellCmd::TogglePopover);
    }

    pub fn cleanup_frame(&self) {
        let p = self.engine.lock().unwrap().frame_path.clone();
        let _ = std::fs::remove_file(p);
    }
}

pub fn spawn(engine: ShellEngine) -> Option<ShellHandle> {
    let (tx, rx) = mpsc::channel::<ShellCmd>();
    let engine = Arc::new(Mutex::new(engine));
    let eng_bg = engine.clone();

    std::thread::Builder::new()
        .name("shell-dbus".into())
        .spawn(move || {
            let Ok(conn) = zbus::blocking::connection::Builder::session()
                .and_then(|b| b.name("dev.claudial.Service"))
                .and_then(|b| b.serve_at("/dev/claudial/Service", ServiceIface { engine: eng_bg }))
                .and_then(|b| b.build())
            else {
                return;
            };
            let iface = conn
                .object_server()
                .interface::<_, ServiceIface>("/dev/claudial/Service")
                .ok();
            while let Ok(cmd) = rx.recv() {
                if let Some(ref ifc) = iface {
                    let em = ifc.signal_emitter();
                    match cmd {
                        ShellCmd::NotifyTopBar => {
                            let _ = zbus::block_on(ServiceIface::top_bar_changed(em));
                        }
                        ShellCmd::NotifyCard => {
                            let _ = zbus::block_on(ServiceIface::card_changed(em));
                        }
                        ShellCmd::TogglePopover => {
                            let _ = zbus::block_on(ServiceIface::toggle_popover(em));
                        }
                    }
                }
            }
        })
        .ok()?;

    Some(ShellHandle { tx, engine })
}
