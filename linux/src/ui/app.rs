//! GTK4 application, frameless details card window, 1 s coordinator tick,
//! D-Bus tray integration, alerts, wake recovery, watchdog, and headless PNG snapshots.

use super::canvas::{Canvas, render_png};
use super::card::{CARD_W, CardView, Hit, needs_compact};
use super::card_extra::{CardCtx, PEAK_TIP, STALE_TIP, STATS_TIP};
use super::theme::{self, Theme};
use super::tray_icon::build_tray_state;
use crate::alerts;
use crate::config::{Store, VERSION, data_dir};
use crate::data::fetch::{LimitsFetcher, LimitsSnapshot, end_in_flight};
use crate::data::history::History;
use crate::data::logs::{self, Stats};
use crate::data::{now, reset_key};
use crate::logf;
use crate::model::{Model, build_model};
use crate::platform::{self, autostart, install, notify, portal, shell_service, single_instance, tray};
use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
enum UiCmd {
    Show(Option<String>),
    Toggle(Option<String>),
    Refresh,
    OpenFolder,
    Quit,
    DataChanged,
    ThemeChanged,
    Wake,
    ShellPresence(bool),
    TrayMenuClosed,
}

struct AppState {
    store: Arc<Store>,
    history: Arc<History>,
    fetcher: Arc<LimitsFetcher>,
    stats: Arc<Mutex<Option<Stats>>>,
    sys_light: Arc<AtomicBool>,
    tray: Option<tray::TrayHandle>,
    shell: Option<shell_service::ShellHandle>,
    demo: bool,
    plain_demo: bool,
    window_mode: bool,
    card: CardView,
    model: Model,
    last_draw_key: String,
    last_tray_key: String,
    last_tick_wall: f64,
    opened_at: Option<Instant>,
    reset_refreshed: HashSet<String>,
    anim_active: bool,
}

impl AppState {
    fn is_light(&self) -> bool {
        match self.store.cfg_str("theme").as_str() {
            "light" => true,
            "dark" => false,
            _ => self.sys_light.load(Ordering::Relaxed),
        }
    }

    fn theme(&self) -> Theme {
        if self.is_light() {
            theme::light()
        } else {
            theme::dark()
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

    fn rebuild_model(&mut self) -> (LimitsSnapshot, bool) {
        let snap = self.fetcher.snapshot();
        let interval = self.store.cfg_u64("limits_refresh_seconds").max(30) as f64;
        let m = build_model(&snap, &self.history, interval, now());
        let changed = m != self.model;
        self.model = m;
        self.card.sync(&self.model);
        (snap, changed)
    }

    fn draw_key(&self, stats: Option<&Stats>, autostart_on: bool) -> String {
        let rows: Vec<String> = self
            .model
            .rows
            .iter()
            .map(|r| format!("{}|{:?}|{}|{}|{:?}", r.key, r.pct_i, r.reset_card, r.pending, r.prev_peak))
            .collect();
        // Round chart "now" to whole pixels so the card doesn't repaint every second while idle.
        let now_px = self
            .model
            .timeline
            .as_ref()
            .map(|t| (t.now_x * 320.0).round() as i32)
            .unwrap_or(-1);
        let st_key = stats
            .map(|s| format!("{:.0}|{}|{:.0}|{:.0}|{}", s.today, s.msgs, s.week, s.burn, s.active))
            .unwrap_or_default();
        format!(
            "{}|{}|{}|{}|{}|{}|{}|{:?}|{}|{}|{}|{}|{now_px}|{st_key}|{:?}|{:?}|{}",
            self.card.view,
            self.card.settings_open,
            self.card.compact,
            self.card.hm_week.get(),
            self.is_light(),
            autostart_on,
            self.model.status,
            self.model.fresh,
            self.model.forecast.as_ref().map(|f| f.text.as_str()).unwrap_or(""),
            self.model.interval_label,
            rows.join(";"),
            self.store.cfg_str("theme"),
            self.card.hover.borrow(),
            self.card.cursor.get().map(|(x, y)| (x as i32, y as i32)),
            self.store.cfg_str("icon_theme"),
        )
    }

    fn sync_tray(&mut self, card_open: bool) {
        let show_weekly = self.store.cfg_bool("menu_bar_shows_weekly");
        let shell_active = self.shell.as_ref().is_some_and(|sh| sh.is_active());
        let five = self.model.rows.iter().find(|r| r.key == "five_hour");
        let wk = self.model.rows.iter().find(|r| r.key == "seven_day");
        let key = format!(
            "{:?}|{:?}|{:?}|{:?}|{}|{}|{}|{}|{}",
            five.map(|r| (&r.pct_i, r.level, &r.reset_card)),
            wk.map(|r| (&r.pct_i, &r.reset_card)),
            self.model.fresh,
            self.model.status,
            self.model.error,
            show_weekly,
            card_open,
            self.card.settings_open,
            shell_active,
        );
        if key == self.last_tray_key {
            return;
        }
        self.last_tray_key = key;
        if let Some(ref th) = self.tray {
            th.update(build_tray_state(&self.model, show_weekly, card_open, !shell_active));
        }
        if let Some(ref sh) = self.shell {
            sh.notify_top_bar();
            sh.notify_card();
        }
    }

    fn update_compact(&mut self, window: &gtk4::ApplicationWindow) {
        if let Ok(ov) = std::env::var("CUW_SCREEN_HEIGHT")
            && let Ok(h) = ov.parse::<i32>()
        {
            self.card.compact = needs_compact(690.0, h);
            return;
        }
        let disp = gtk4::prelude::WidgetExt::display(window);
        let mons = disp.monitors();
        if let Some(obj) = mons.item(0)
            && let Ok(mon) = obj.downcast::<gdk::Monitor>()
        {
            let avail = mon.geometry().height() - 60;
            self.card.compact = needs_compact(690.0, avail);
        }
    }
}

fn spawn_fetcher_thread(fetcher: &Arc<LimitsFetcher>) {
    let f = fetcher.clone();
    std::thread::Builder::new()
        .name("limits".into())
        .spawn(move || f.run())
        .ok();
}

pub fn run(demo: bool, window_mode: bool) -> Result<(), String> {
    let store = Arc::new(Store::load(!demo));
    let history = Arc::new(History::load(demo));
    let fetcher = Arc::new(LimitsFetcher::new(store.clone(), history.clone(), demo));
    let stats: Arc<Mutex<Option<Stats>>> = Arc::new(Mutex::new(None));
    let sys_light = Arc::new(AtomicBool::new(false));
    let plain_demo = demo && std::env::var_os("CUW_DEMO_NO_CHIP").is_some();

    let (cmd_tx, cmd_rx) = mpsc::channel::<UiCmd>();
    let cmd_rx = Rc::new(RefCell::new(cmd_rx));

    // Single-instance Unix socket (skipped in --demo / --window so dev previews never collide)
    let _instance_guard = if !demo && !window_mode {
        let tx = cmd_tx.clone();
        match single_instance::acquire(move |cmd| match cmd.as_str() {
            "show" => {
                let _ = tx.send(UiCmd::Show(None));
            }
            "toggle" => {
                let _ = tx.send(UiCmd::Toggle(None));
            }
            "refresh" => {
                let _ = tx.send(UiCmd::Refresh);
            }
            "quit" => {
                let _ = tx.send(UiCmd::Quit);
            }
            _ => {}
        }) {
            Some(g) => Some(g),
            None => return Ok(()), // Existing instance was activated
        }
    } else {
        None
    };

    logf!(
        "starting Claudial {VERSION} (linux{}{})",
        if demo { ", demo" } else { "" },
        if window_mode { ", window" } else { "" }
    );

    // Wire fetcher -> UI notification
    {
        let tx = cmd_tx.clone();
        *fetcher.on_update.lock().unwrap() = Some(Box::new(move || {
            let _ = tx.send(UiCmd::DataChanged);
        }));
    }

    // Start background threads: limits poller, activity scanner, portal theme + logind wake
    spawn_fetcher_thread(&fetcher);
    {
        let tx = cmd_tx.clone();
        logs::spawn(store.clone(), stats.clone(), demo, Box::new(move || {
            let _ = tx.send(UiCmd::DataChanged);
        }));
    }
    {
        let tx_t = cmd_tx.clone();
        let tx_w = cmd_tx.clone();
        portal::spawn_watchers(
            sys_light.clone(),
            move |_| {
                let _ = tx_t.send(UiCmd::ThemeChanged);
            },
            move || {
                let _ = tx_w.send(UiCmd::Wake);
            },
        );
    }

    // Build initial model + start D-Bus top-bar indicator & native GNOME Shell service
    let interval = store.cfg_u64("limits_refresh_seconds").max(30) as f64;
    let init_snap = fetcher.snapshot();
    let init_model = build_model(&init_snap, &history, interval, now());
    let init_tray = build_tray_state(&init_model, store.cfg_bool("menu_bar_shows_weekly"), window_mode, true);

    // Set straight from the D-Bus thread, so it is already true when the card loses focus.
    let tray_menu_open = Arc::new(AtomicBool::new(false));
    let tray_handle = {
        let tx = cmd_tx.clone();
        let menu_open = tray_menu_open.clone();
        tray::spawn(init_tray, move |ev| match ev {
            tray::TrayEvent::ToggleCard(tok) => {
                let _ = tx.send(UiCmd::Toggle(tok));
            }
            tray::TrayEvent::Refresh => {
                let _ = tx.send(UiCmd::Refresh);
            }
            tray::TrayEvent::OpenFolder => {
                let _ = tx.send(UiCmd::OpenFolder);
            }
            tray::TrayEvent::Quit => {
                let _ = tx.send(UiCmd::Quit);
            }
            tray::TrayEvent::MenuOpen(open) => {
                menu_open.store(open, Ordering::Relaxed);
                if !open {
                    let _ = tx.send(UiCmd::TrayMenuClosed);
                }
            }
        })
    };

    let shell_handle = {
        let tx = cmd_tx.clone();
        let eng = shell_service::ShellEngine::new(
            store.clone(),
            history.clone(),
            fetcher.clone(),
            stats.clone(),
            sys_light.clone(),
            demo,
            plain_demo,
            Box::new(move |act| match act {
                shell_service::ShellAction::ShellPresence(active) => {
                    let _ = tx.send(UiCmd::ShellPresence(active));
                }
                shell_service::ShellAction::Refresh => {
                    let _ = tx.send(UiCmd::Refresh);
                }
                shell_service::ShellAction::OpenFolder => {
                    let _ = tx.send(UiCmd::OpenFolder);
                }
                shell_service::ShellAction::Quit => {
                    let _ = tx.send(UiCmd::Quit);
                }
                shell_service::ShellAction::StateMutated => {
                    let _ = tx.send(UiCmd::DataChanged);
                }
            }),
        );
        shell_service::spawn(eng)
    };

    let mut card = CardView::new();
    if let Some(v) = store.state.lock().unwrap().get("view").and_then(Value::as_str)
        && matches!(v, "bars" | "rings")
    {
        card.view = v.to_string();
    }
    card.sync(&init_model);

    let state = Rc::new(RefCell::new(AppState {
        store: store.clone(),
        history: history.clone(),
        fetcher: fetcher.clone(),
        stats: stats.clone(),
        sys_light: sys_light.clone(),
        tray: tray_handle,
        shell: shell_handle,
        demo,
        plain_demo,
        window_mode,
        card,
        model: init_model,
        last_draw_key: String::new(),
        last_tray_key: String::new(),
        last_tick_wall: now(),
        opened_at: None,
        reset_refreshed: HashSet::new(),
        anim_active: false,
    }));

    let app = gtk4::Application::builder()
        .application_id("dev.claudial.app")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();

    let state_act = state.clone();
    let rx_act = cmd_rx.clone();
    let tx_act = cmd_tx.clone();

    app.connect_activate(move |app| {
        // Keep the GTK main loop alive even when the card window is hidden!
        let _hold = app.hold();
        // Store the guard on the application so it stays alive until app.quit().
        unsafe {
            app.set_data("claudial-hold", _hold);
        }

        // Transparent window CSS so Cairo's rounded 16px card has clean alpha corners.
        let css = gtk4::CssProvider::new();
        css.load_from_data(
            "window.claudial-card { background-color: transparent; background-image: none; box-shadow: none; }",
        );
        if let Some(disp) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &disp,
                &css,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let win = gtk4::ApplicationWindow::builder()
            .application(app)
            .title("Claudial")
            .decorated(false)
            .resizable(false)
            .default_width(CARD_W as i32)
            .default_height(400)
            .build();
        win.add_css_class("claudial-card");
        win.set_icon_name(Some(install::icon_name_for(state_act.borrow().store.icon_theme())));

        let area = gtk4::DrawingArea::new();
        area.set_content_width(CARD_W as i32);
        area.set_content_height(400);
        area.set_can_focus(true);
        win.set_child(Some(&area));

        // Right-click context menu on the card (matching macOS)
        let menu_model = gio::Menu::new();
        menu_model.append(Some("Refresh now"), Some("win.refresh"));
        menu_model.append(Some("Open data folder"), Some("win.folder"));
        let sec2 = gio::Menu::new();
        sec2.append(Some("Quit Claudial"), Some("win.quit"));
        menu_model.append_section(None, &sec2);
        let popover = gtk4::PopoverMenu::from_model(Some(&menu_model));
        popover.set_parent(&area);
        popover.set_has_arrow(false);

        {
            let act_ref = gio::SimpleAction::new("refresh", None);
            let tx = tx_act.clone();
            act_ref.connect_activate(move |_, _| {
                let _ = tx.send(UiCmd::Refresh);
            });
            win.add_action(&act_ref);

            let act_dir = gio::SimpleAction::new("folder", None);
            let tx = tx_act.clone();
            act_dir.connect_activate(move |_, _| {
                let _ = tx.send(UiCmd::OpenFolder);
            });
            win.add_action(&act_dir);

            let act_quit = gio::SimpleAction::new("quit", None);
            let tx = tx_act.clone();
            act_quit.connect_activate(move |_, _| {
                let _ = tx.send(UiCmd::Quit);
            });
            win.add_action(&act_quit);
        }

        // Helper: resize window to fit card height cleanly
        let resize_card = {
            let st = state_act.clone();
            let win_c = win.clone();
            let area_c = area.clone();
            move || {
                let mut s = st.borrow_mut();
                s.update_compact(&win_c);
                let cfg = s.store.cfg();
                let stats_g = s.stats.lock().unwrap().clone();
                let ctx = CardCtx {
                    stats: stats_g.as_ref(),
                    cfg: &cfg,
                    autostart: autostart::is_enabled(),
                    demo: s.demo,
                    plain_demo: s.plain_demo,
                    sign_in_label: s.sign_in_label(),
                };
                let h = s.card.height(&s.model, &ctx).ceil() as i32;
                let w = CARD_W as i32;
                if area_c.content_height() != h {
                    area_c.set_content_width(w);
                    area_c.set_content_height(h);
                    win_c.set_default_size(w, h);
                }
            }
        };

        // Helper: ensure 60fps animation timer runs ONLY while animating
        let maybe_start_anim = {
            let st = state_act.clone();
            let area_c = area.clone();
            let win_c = win.clone();
            move || {
                let should = {
                    let mut s = st.borrow_mut();
                    if s.anim_active || !win_c.is_visible() || !s.card.animating(&s.model) {
                        false
                    } else {
                        s.anim_active = true;
                        true
                    }
                };
                if should {
                    let st2 = st.clone();
                    let area2 = area_c.clone();
                    let win2 = win_c.clone();
                    glib::timeout_add_local(Duration::from_millis(16), move || {
                        let keep = {
                            let mut s = st2.borrow_mut();
                            let active = win2.is_visible() && s.card.animating(&s.model);
                            if !active {
                                s.anim_active = false;
                            }
                            active
                        };
                        area2.queue_draw();
                        if keep {
                            glib::ControlFlow::Continue
                        } else {
                            glib::ControlFlow::Break
                        }
                    });
                }
            }
        };

        // Helper: show/hide card
        let show_card = {
            let st = state_act.clone();
            let win_c = win.clone();
            let area_c = area.clone();
            let resize_c = resize_card.clone();
            let anim_c = maybe_start_anim.clone();
            move |token: Option<String>| {
                {
                    let mut s = st.borrow_mut();
                    s.card.settings_open = false;
                    s.card.hm_week.set(0);
                    s.rebuild_model();
                    let m = s.model.clone();
                    s.card.replay(&m);
                    s.opened_at = Some(Instant::now());
                    s.last_draw_key.clear();
                    s.sync_tray(true);
                }
                resize_c();
                if let Some(tok) = token {
                    win_c.set_startup_id(&tok);
                }
                win_c.present();
                area_c.queue_draw();
                anim_c();
            }
        };

        let hide_card = {
            let st = state_act.clone();
            let win_c = win.clone();
            let pop_c = popover.clone();
            move || {
                pop_c.popdown();
                win_c.set_visible(false);
                let mut s = st.borrow_mut();
                s.card.settings_open = false;
                s.card.hover.replace(None);
                s.card.cursor.set(None);
                s.opened_at = None;
                s.sync_tray(false);
            }
        };

        // Drawing callback
        {
            let st = state_act.clone();
            area.set_draw_func(move |_area, cr, _w, _h| {
                let s = st.borrow();
                let t = s.theme();
                let cfg = s.store.cfg();
                let stats_g = s.stats.lock().unwrap().clone();
                let ctx = CardCtx {
                    stats: stats_g.as_ref(),
                    cfg: &cfg,
                    autostart: autostart::is_enabled(),
                    demo: s.demo,
                    plain_demo: s.plain_demo,
                    sign_in_label: s.sign_in_label(),
                };
                let mut canvas = Canvas::new(cr);
                s.card.draw(&mut canvas, &t, &s.model, &ctx);
            });
        }

        // Pointer hover + tooltips
        {
            let motion = gtk4::EventControllerMotion::new();
            let st = state_act.clone();
            let area_c = area.clone();
            motion.connect_motion(move |_, x, y| {
                let (x, y) = (x as f32, y as f32);
                let (changed, tip, is_clickable) = {
                    let s = st.borrow();
                    let hit = s.card.hit_at(x, y);
                    let prev = s.card.hover.borrow().clone();
                    let need = hit != prev || matches!(hit, Some(Hit::Cell(..)));
                    if need {
                        s.card.hover.replace(hit.clone());
                        s.card.cursor.set(Some((x, y)));
                    }
                    let tip = match &hit {
                        Some(Hit::StatsTip) => Some(STATS_TIP),
                        Some(Hit::PeakTip) => Some(PEAK_TIP),
                        Some(Hit::StaleTip) => Some(STALE_TIP),
                        Some(Hit::Refresh) => Some("Refresh now (Ctrl+R)"),
                        Some(Hit::View) => Some("Switch between rings and bars"),
                        Some(Hit::Gear) => Some("Settings"),
                        _ => None,
                    };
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
                    (need, tip, clickable)
                };
                area_c.set_tooltip_text(tip);
                area_c.set_cursor_from_name(Some(if is_clickable { "pointer" } else { "default" }));
                if changed {
                    area_c.queue_draw();
                }
            });
            let st_l = state_act.clone();
            let area_l = area.clone();
            motion.connect_leave(move |_| {
                let s = st_l.borrow();
                let had = s.card.hover.borrow().is_some();
                s.card.hover.replace(None);
                s.card.cursor.set(None);
                area_l.set_tooltip_text(None);
                area_l.set_cursor_from_name(Some("default"));
                if had {
                    area_l.queue_draw();
                }
            });
            area.add_controller(motion);
        }

        // Left-click handling + header drag-to-move
        {
            let click = gtk4::GestureClick::builder().button(1).build();
            let st = state_act.clone();
            let win_c = win.clone();
            let area_c = area.clone();
            let resize_c = resize_card.clone();
            let anim_c = maybe_start_anim.clone();
            let tx_c = tx_act.clone();
            click.connect_pressed(move |gesture, _n, x, y| {
                let (xf, yf) = (x as f32, y as f32);
                let hit = st.borrow().card.hit_at(xf, yf);
                if hit.is_none() && yf <= 52.0 {
                    // Drag anywhere on the empty header area to move the card window.
                    if let Some(surface) = win_c.surface()
                        && let Ok(tl) = surface.downcast::<gdk::Toplevel>()
                        && let Some(dev) = gesture.device()
                    {
                        tl.begin_move(&dev, 1, x, y, gesture.current_event_time());
                    }
                    return;
                }
                let Some(hit) = hit else { return };
                match hit {
                    Hit::View => {
                        {
                            let mut s = st.borrow_mut();
                            s.card.view = if s.card.view == "bars" { "rings".into() } else { "bars".into() };
                            s.card.settings_open = false;
                            let v = s.card.view.clone();
                            s.store.state.lock().unwrap().insert("view".into(), json!(v));
                            s.store.save_state();
                            let m = s.model.clone();
                            s.card.replay(&m);
                            s.last_draw_key.clear();
                        }
                        resize_c();
                        area_c.queue_draw();
                        anim_c();
                    }
                    Hit::Gear => {
                        {
                            let mut s = st.borrow_mut();
                            s.card.settings_open = !s.card.settings_open;
                            s.last_draw_key.clear();
                        }
                        resize_c();
                        area_c.queue_draw();
                    }
                    Hit::Done => {
                        {
                            let mut s = st.borrow_mut();
                            s.card.settings_open = false;
                            s.last_draw_key.clear();
                        }
                        resize_c();
                        area_c.queue_draw();
                    }
                    Hit::WeekPrev => {
                        let s = st.borrow();
                        let cur = s.card.hm_week.get();
                        s.card.hm_week.set((cur + 1).min(logs::WEEKS - 1));
                        area_c.queue_draw();
                    }
                    Hit::WeekNext => {
                        let s = st.borrow();
                        s.card.hm_week.set(s.card.hm_week.get().saturating_sub(1));
                        area_c.queue_draw();
                    }
                    Hit::Refresh | Hit::Retry => {
                        let _ = tx_c.send(UiCmd::Refresh);
                    }
                    Hit::Guide => {
                        platform::open_target(platform::SETUP_GUIDE_URL);
                    }
                    Hit::Folder => {
                        let _ = tx_c.send(UiCmd::OpenFolder);
                    }
                    Hit::Quit => {
                        let _ = tx_c.send(UiCmd::Quit);
                    }
                    Hit::Set(key, val) => {
                        let mut need_refresh = false;
                        let mut icon_changed = None;
                        {
                            let mut s = st.borrow_mut();
                            if key == "autostart" {
                                let on = val.as_bool().unwrap_or(false);
                                if !s.demo {
                                    let exec = install::preferred_exec_path();
                                    let icon = install::icon_name_for(s.store.icon_theme());
                                    if let Err(e) = autostart::set_enabled(on, &exec, icon) {
                                        logf!("WARNING couldn't update autostart: {e}");
                                    }
                                }
                            } else {
                                let mut ch = Map::new();
                                ch.insert(key.to_string(), val.clone());
                                s.store.update_cfg(&ch);
                                if key == "show_model_limits" || key == "limits_refresh_seconds" {
                                    need_refresh = true;
                                }
                                if key == "icon_theme" {
                                    let th = s.store.icon_theme();
                                    icon_changed = Some(th);
                                    if !s.demo {
                                        install::apply_app_icon(th);
                                    }
                                }
                            }
                            s.rebuild_model();
                            s.last_draw_key.clear();
                            s.sync_tray(win_c.is_visible());
                        }
                        if let Some(th) = icon_changed {
                            win_c.set_icon_name(Some(install::icon_name_for(th)));
                        }
                        if need_refresh {
                            st.borrow().fetcher.refresh_now();
                        }
                        resize_c();
                        area_c.queue_draw();
                    }
                    Hit::Cell(..) | Hit::StatsTip | Hit::PeakTip | Hit::StaleTip => {}
                }
            });
            area.add_controller(click);
        }

        // Right-click opens context menu on the card
        {
            let rclick = gtk4::GestureClick::builder().button(3).build();
            let pop_c = popover.clone();
            rclick.connect_pressed(move |_, _, x, y| {
                pop_c.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
                pop_c.popup();
            });
            area.add_controller(rclick);
        }

        // Keyboard shortcuts: Esc closes the card (including from Settings); Ctrl+R refreshes.
        {
            let keys = gtk4::EventControllerKey::new();
            let hide_c = hide_card.clone();
            let st = state_act.clone();
            let tx_c = tx_act.clone();
            let app_c = app.clone();
            keys.connect_key_pressed(move |_, key, _, mods| {
                if key == gdk::Key::Escape {
                    if st.borrow().window_mode {
                        app_c.quit();
                    } else {
                        hide_c();
                    }
                    return glib::Propagation::Stop;
                }
                if mods.contains(gdk::ModifierType::CONTROL_MASK)
                    && matches!(key, gdk::Key::r | gdk::Key::R)
                {
                    let _ = tx_c.send(UiCmd::Refresh);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            win.add_controller(keys);
        }

        // Click outside (focus lost) closes the card in normal mode, with a brief grace window
        // so Wayland focus handoff right after opening never immediately hides it. The card stays
        // while the tray icon's menu is open: KDE dismisses open menus when a window closes.
        {
            let st = state_act.clone();
            let menu_open = tray_menu_open.clone();
            let hide_c = hide_card.clone();
            let pop_c = popover.clone();
            win.connect_is_active_notify(move |w| {
                if w.is_active() || !w.is_visible() || pop_c.is_visible() || menu_open.load(Ordering::Relaxed) {
                    return;
                }
                let should_hide = {
                    let s = st.borrow();
                    if s.window_mode {
                        false
                    } else {
                        s.opened_at.is_none_or(|t| t.elapsed() > Duration::from_millis(350))
                    }
                };
                if should_hide {
                    hide_c();
                }
            });
        }

        // Closing the window hides it (unless --window mode, where closing exits)
        {
            let st = state_act.clone();
            let hide_c = hide_card.clone();
            let app_c = app.clone();
            win.connect_close_request(move |_| {
                if st.borrow().window_mode {
                    app_c.quit();
                    glib::Propagation::Proceed
                } else {
                    hide_c();
                    glib::Propagation::Stop
                }
            });
        }

        // Fast 50ms command-channel poll (wakes cleanly for D-Bus tray / IPC / worker events)
        {
            let st = state_act.clone();
            let rx_c = rx_act.clone();
            let win_c = win.clone();
            let area_c = area.clone();
            let app_c = app.clone();
            let show_c = show_card.clone();
            let hide_c = hide_card.clone();
            let resize_c = resize_card.clone();
            let anim_c = maybe_start_anim.clone();
            let menu_open = tray_menu_open.clone();
            glib::timeout_add_local(Duration::from_millis(50), move || {
                let mut cmds = Vec::new();
                while let Ok(c) = rx_c.borrow().try_recv() {
                    cmds.push(c);
                }
                let mut need_sync = false;
                for c in cmds {
                    match c {
                        UiCmd::Show(tok) => {
                            let handled_by_shell = st.borrow().shell.as_ref().is_some_and(|sh| {
                                if sh.is_active() {
                                    sh.toggle_popover();
                                    true
                                } else {
                                    false
                                }
                            });
                            if !handled_by_shell {
                                show_c(tok);
                            }
                        }
                        UiCmd::Toggle(tok) => {
                            if win_c.is_visible() {
                                hide_c();
                            } else {
                                show_c(tok);
                            }
                        }
                        UiCmd::TrayMenuClosed => {
                            // Now do what losing focus to the menu would have done. The short wait
                            // lets a click on "Hide Claudial" arrive first, or focus come back.
                            let (st, win, hide) = (st.clone(), win_c.clone(), hide_c.clone());
                            let menu_open = menu_open.clone();
                            glib::timeout_add_local_once(Duration::from_millis(200), move || {
                                if win.is_visible()
                                    && !win.is_active()
                                    && !menu_open.load(Ordering::Relaxed)
                                    && !st.borrow().window_mode
                                {
                                    hide();
                                }
                            });
                        }
                        UiCmd::ShellPresence(_active) => {
                            st.borrow_mut().sync_tray(win_c.is_visible());
                        }
                        UiCmd::Refresh => {
                            st.borrow().fetcher.refresh_by_user();
                        }
                        UiCmd::OpenFolder => {
                            platform::open_folder(&data_dir());
                        }
                        UiCmd::Quit => {
                            let s = st.borrow();
                            s.fetcher.stopped.store(true, Ordering::Relaxed);
                            if let Some(ref sh) = s.shell {
                                sh.cleanup_frame();
                            }
                            end_in_flight();
                            app_c.quit();
                            return glib::ControlFlow::Break;
                        }
                        UiCmd::Wake => {
                            let s = st.borrow();
                            s.fetcher.set_heartbeat(now());
                            s.fetcher.refresh_now();
                        }
                        UiCmd::DataChanged | UiCmd::ThemeChanged => {
                            need_sync = true;
                        }
                    }
                }
                if need_sync {
                    let notifications = {
                        let mut s = st.borrow_mut();
                        let (snap, _) = s.rebuild_model();
                        let notes = if !s.demo {
                            alerts::check(&s.store, &snap, &s.model, chrono::Utc::now())
                        } else {
                            Vec::new()
                        };
                        s.sync_tray(win_c.is_visible());
                        notes
                    };
                    let icon = install::icon_name_for(st.borrow().store.icon_theme());
                    for (title, body) in notifications {
                        notify::send(&title, &body, icon);
                    }
                    if win_c.is_visible() {
                        resize_c();
                        area_c.queue_draw();
                        anim_c();
                    }
                }
                glib::ControlFlow::Continue
            });
        }

        // 1-second housekeeping tick: sleep/wake wall-clock check, watchdog, pending-reset refresh,
        // countdown updates, and idle-safe redraws.
        {
            let st = state_act.clone();
            let win_c = win.clone();
            let area_c = area.clone();
            let resize_c = resize_card.clone();
            let anim_c = maybe_start_anim.clone();
            glib::timeout_add_local(Duration::from_secs(1), move || {
                let mut should_redraw = false;
                let mut should_resize = false;
                let notifications: Vec<(String, String)>;
                {
                    let mut s = st.borrow_mut();
                    let t = now();
                    if t - s.last_tick_wall > 30.0 {
                        logf!("wake detected (wall clock gap {:.0}s)", t - s.last_tick_wall);
                        s.fetcher.set_heartbeat(t);
                        s.fetcher.refresh_now();
                    }
                    s.last_tick_wall = t;

                    // Watchdog: replace stuck fetcher thread
                    if !s.demo && s.fetcher.overdue() {
                        logf!("WARNING limits poller stalled; restarting");
                        s.fetcher.stopped.store(true, Ordering::Relaxed);
                        end_in_flight();
                        let nf = Arc::new(LimitsFetcher::new(
                            s.store.clone(),
                            s.history.clone(),
                            s.demo,
                        ));
                        let cb = s.fetcher.on_update.lock().unwrap().take();
                        *nf.on_update.lock().unwrap() = cb;
                        spawn_fetcher_thread(&nf);
                        s.fetcher = nf;
                    }

                    let (snap, _) = s.rebuild_model();

                    // One refresh per window when its reset time passes
                    let pending_keys: Vec<String> = s
                        .model
                        .rows
                        .iter()
                        .filter(|r| r.pending)
                        .filter_map(|r| {
                            snap.windows
                                .get(&r.key)
                                .map(|w| format!("{}|{}", r.key, reset_key(w.resets.as_ref())))
                        })
                        .collect();
                    for rk in pending_keys {
                        if s.reset_refreshed.insert(rk) {
                            s.fetcher.refresh_now();
                        }
                    }

                    notifications = if !s.demo {
                        alerts::check(&s.store, &snap, &s.model, chrono::Utc::now())
                    } else {
                        Vec::new()
                    };

                    s.sync_tray(win_c.is_visible());

                    if win_c.is_visible() {
                        let stats_g = s.stats.lock().unwrap().clone();
                        let key = s.draw_key(stats_g.as_ref(), autostart::is_enabled());
                        if key != s.last_draw_key {
                            s.last_draw_key = key;
                            should_redraw = true;
                            should_resize = true;
                        }
                    }
                }
                let icon = install::icon_name_for(st.borrow().store.icon_theme());
                for (title, body) in notifications {
                    notify::send(&title, &body, icon);
                }
                if should_resize {
                    resize_c();
                }
                if should_redraw {
                    area_c.queue_draw();
                    anim_c();
                }
                glib::ControlFlow::Continue
            });
        }

        // In --demo or --window mode, open the card right away so the user sees it immediately.
        // In normal startup (e.g. login autostart), live quietly in the top bar (unless no tray).
        let open_now = {
            let s = state_act.borrow();
            s.demo || s.window_mode || s.tray.is_none()
        };
        if open_now {
            show_card(None);
        }
    });

    // Pass empty argv to GTK so our custom CLI flags (--demo, --window, etc.) don't trigger GTK errors.
    app.run_with_args::<&str>(&[]);

    if let Some(ref sh) = state.borrow().shell {
        sh.cleanup_frame();
    }
    fetcher.stopped.store(true, Ordering::Relaxed);
    end_in_flight();
    Ok(())
}

/// Headless PNG snapshot generator (`claudial --snapshot <dir>`), matching macOS `Snapshot.swift`
/// and Windows `readme_screenshots.py`. Uses demo numbers and synthetic logs only.
pub fn snapshot(out_dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let store = Arc::new(Store::load(false));
    let history = Arc::new(History::load(true));
    let fetcher = LimitsFetcher::new(store.clone(), history.clone(), true);
    let stats = logs::demo_stats(now());

    // Populate demo data once
    fetcher.poll_once();
    let snap = fetcher.snapshot();
    let model_ok = build_model(&snap, &history, 120.0, now());

    let cfg = store.cfg();
    let render_one = |name: &str, view: &str, settings: bool, light: bool, m: &Model, with_stats: bool| -> Result<(), String> {
        let mut card = CardView::new();
        card.view = view.to_string();
        card.settings_open = settings;
        card.snapshot = true;
        card.sync(m);
        let ctx = CardCtx {
            stats: if with_stats { Some(&stats) } else { None },
            cfg: &cfg,
            autostart: true,
            demo: true,
            plain_demo: true,
            sign_in_label: "demo data",
        };
        let t = if light { theme::light() } else { theme::dark() };
        let h = card.height(m, &ctx).ceil();
        let path = out_dir.join(name);
        render_png(CARD_W, h, 2.0, &path, |c| {
            card.draw(c, &t, m, &ctx);
        })
        .map_err(|e| format!("{name}: {e}"))?;
        println!("wrote {}", path.display());
        Ok(())
    };

    render_one("card-rings.png", "rings", false, false, &model_ok, true)?;
    render_one("card-rings-light.png", "rings", false, true, &model_ok, true)?;
    render_one("card-bars.png", "bars", false, false, &model_ok, true)?;
    render_one("card-bars-light.png", "bars", false, true, &model_ok, true)?;
    render_one("card-settings.png", "rings", true, false, &model_ok, true)?;
    render_one("card-settings-light.png", "rings", true, true, &model_ok, true)?;

    for (status, file) in [
        ("setup", "first-run-setup.png"),
        ("signin", "first-run-signin.png"),
        ("expired", "first-run-expired.png"),
    ] {
        let empty_snap = LimitsSnapshot {
            windows: Default::default(),
            plan: None,
            status: status.into(),
            error: if status == "expired" { "Sign-in expired".into() } else { String::new() },
            updated: None,
        };
        let m = build_model(&empty_snap, &history, 120.0, now());
        render_one(file, "rings", false, false, &m, false)?;
    }

    Ok(())
}
