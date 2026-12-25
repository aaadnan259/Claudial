//! Native Linux top-bar indicator implementing `org.kde.StatusNotifierItem` (with
//! `XAyatanaLabel` for Ubuntu GNOME AppIndicators and `IconPixmap` for dynamic rings)
//! plus `com.canonical.dbusmenu` over session D-Bus via `zbus`.
//!
//! Automatically re-registers if `org.kde.StatusNotifierWatcher` restarts (e.g. GNOME Shell,
//! KDE Plasma, or Waybar restart).

use crate::logf;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};
use zbus::blocking::Connection;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

#[derive(Clone, Debug)]
pub enum TrayEvent {
    ToggleCard(Option<String>), // optional XDG activation token
    Refresh,
    OpenFolder,
    Quit,
    MenuOpen(bool), // the tray icon's own menu opened or closed
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrayState {
    pub pixmaps: Vec<(i32, i32, Vec<u8>)>,
    pub label: String,
    pub tooltip_title: String,
    pub tooltip_body: String,
    pub card_open: bool,
    pub visible: bool,
}

impl Default for TrayState {
    fn default() -> Self {
        TrayState {
            pixmaps: Vec::new(),
            label: String::new(),
            tooltip_title: "Claudial".into(),
            tooltip_body: "Loading…".into(),
            card_open: false,
            visible: true,
        }
    }
}

struct Shared {
    state: Mutex<TrayState>,
    revision: Mutex<u32>,
    activation_token: Mutex<Option<String>>,
    on_event: Box<dyn Fn(TrayEvent) + Send + Sync>,
}

struct SniService {
    shared: Arc<Shared>,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl SniService {
    #[zbus(property)]
    fn category(&self) -> &'static str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &'static str {
        "claudial"
    }

    #[zbus(property)]
    fn title(&self) -> &'static str {
        "Claudial"
    }

    #[zbus(property)]
    fn status(&self) -> &'static str {
        if self.shared.state.lock().unwrap().visible {
            "Active"
        } else {
            "Passive"
        }
    }

    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> &'static str {
        ""
    }

    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked("/MenuBar")
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn icon_name(&self) -> &'static str {
        // Empty string tells KDE/GNOME/Waybar to use our dynamic IconPixmap ring.
        ""
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
        self.shared.state.lock().unwrap().pixmaps.clone()
    }

    #[zbus(property)]
    fn overlay_icon_name(&self) -> &'static str {
        ""
    }

    #[zbus(property)]
    fn overlay_icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
        Vec::new()
    }

    #[zbus(property)]
    fn attention_icon_name(&self) -> &'static str {
        ""
    }

    #[zbus(property)]
    fn attention_icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
        Vec::new()
    }

    #[zbus(property)]
    fn attention_movie_name(&self) -> &'static str {
        ""
    }

    #[zbus(property)]
    fn tool_tip(&self) -> (String, Vec<(i32, i32, Vec<u8>)>, String, String) {
        let s = self.shared.state.lock().unwrap();
        (String::new(), Vec::new(), s.tooltip_title.clone(), s.tooltip_body.clone())
    }

    #[zbus(property, name = "XAyatanaLabel")]
    fn x_ayatana_label(&self) -> String {
        self.shared.state.lock().unwrap().label.clone()
    }

    #[zbus(property, name = "XAyatanaLabelGuide")]
    fn x_ayatana_label_guide(&self) -> &'static str {
        "100% · 100%"
    }

    fn provide_xdg_activation_token(&self, token: String) {
        if !token.is_empty() {
            *self.shared.activation_token.lock().unwrap() = Some(token);
        }
    }

    fn activate(&self, _x: i32, _y: i32) {
        let tok = self.shared.activation_token.lock().unwrap().take();
        (self.shared.on_event)(TrayEvent::ToggleCard(tok));
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {
        let tok = self.shared.activation_token.lock().unwrap().take();
        (self.shared.on_event)(TrayEvent::ToggleCard(tok));
    }

    #[zbus(name = "XAyatanaSecondaryActivate")]
    fn x_ayatana_secondary_activate(&self, _timestamp: u32) {
        let tok = self.shared.activation_token.lock().unwrap().take();
        (self.shared.on_event)(TrayEvent::ToggleCard(tok));
    }

    fn context_menu(&self, _x: i32, _y: i32) {
        let tok = self.shared.activation_token.lock().unwrap().take();
        (self.shared.on_event)(TrayEvent::ToggleCard(tok));
    }

    fn scroll(&self, _delta: i32, _orientation: String) {}

    #[zbus(signal)]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_title(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_status(emitter: &SignalEmitter<'_>, status: &str) -> zbus::Result<()>;

    #[zbus(signal, name = "XAyatanaNewLabel")]
    async fn x_ayatana_new_label(emitter: &SignalEmitter<'_>, label: &str, guide: &str) -> zbus::Result<()>;
}

type MenuItem = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

struct DbusMenu {
    shared: Arc<Shared>,
}

fn make_item(id: i32, props: Vec<(&str, Value<'_>)>, children: Vec<OwnedValue>) -> MenuItem {
    let mut map = HashMap::new();
    for (k, v) in props {
        if let Ok(ov) = OwnedValue::try_from(v) {
            map.insert(k.to_string(), ov);
        }
    }
    (id, map, children)
}

impl DbusMenu {
    fn items(&self) -> Vec<MenuItem> {
        let open = self.shared.state.lock().unwrap().card_open;
        let show_label = if open { "Hide Claudial" } else { "Show Claudial" };
        vec![
            make_item(
                1,
                vec![
                    ("label", Value::from(show_label)),
                    ("enabled", Value::from(true)),
                    ("visible", Value::from(true)),
                ],
                vec![],
            ),
            make_item(
                2,
                vec![
                    ("label", Value::from("Refresh now")),
                    ("enabled", Value::from(true)),
                    ("visible", Value::from(true)),
                ],
                vec![],
            ),
            make_item(
                3,
                vec![
                    ("label", Value::from("Open data folder")),
                    ("enabled", Value::from(true)),
                    ("visible", Value::from(true)),
                ],
                vec![],
            ),
            make_item(
                4,
                vec![("type", Value::from("separator")), ("visible", Value::from(true))],
                vec![],
            ),
            make_item(
                5,
                vec![
                    ("label", Value::from("Quit Claudial")),
                    ("enabled", Value::from(true)),
                    ("visible", Value::from(true)),
                ],
                vec![],
            ),
        ]
    }
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl DbusMenu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> &'static str {
        "ltr"
    }

    #[zbus(property)]
    fn status(&self) -> &'static str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    fn get_layout(&self, parent_id: i32, _recursion_depth: i32, _property_names: Vec<String>) -> (u32, MenuItem) {
        let rev = *self.shared.revision.lock().unwrap();
        let all = self.items();
        if parent_id == 0 {
            let children: Vec<OwnedValue> = all
                .into_iter()
                .filter_map(|it| OwnedValue::try_from(Value::from(it)).ok())
                .collect();
            let root = make_item(0, vec![("children-display", Value::from("submenu"))], children);
            (rev, root)
        } else if let Some(found) = all.into_iter().find(|it| it.0 == parent_id) {
            (rev, found)
        } else {
            (rev, make_item(parent_id, vec![], vec![]))
        }
    }

    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        _property_names: Vec<String>,
    ) -> Vec<(i32, HashMap<String, OwnedValue>)> {
        let all = self.items();
        all.into_iter()
            .filter(|it| ids.is_empty() || ids.contains(&it.0))
            .map(|(id, props, _)| (id, props))
            .collect()
    }

    fn get_property(&self, id: i32, name: String) -> OwnedValue {
        for (item_id, props, _) in self.items() {
            if item_id == id
                && let Some(v) = props.get(&name)
                && let Ok(c) = v.try_clone()
            {
                return c;
            }
        }
        OwnedValue::from(0u8)
    }

    fn event(&self, id: i32, event_id: String, _data: OwnedValue, _timestamp: u32) {
        match event_id.as_str() {
            "opened" if id == 0 => return (self.shared.on_event)(TrayEvent::MenuOpen(true)),
            "closed" if id == 0 => return (self.shared.on_event)(TrayEvent::MenuOpen(false)),
            "clicked" => {}
            _ => return,
        }
        match id {
            1 => {
                let tok = self.shared.activation_token.lock().unwrap().take();
                (self.shared.on_event)(TrayEvent::ToggleCard(tok));
            }
            2 => (self.shared.on_event)(TrayEvent::Refresh),
            3 => (self.shared.on_event)(TrayEvent::OpenFolder),
            5 => (self.shared.on_event)(TrayEvent::Quit),
            _ => {}
        }
    }

    fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        for (id, ev, data, ts) in events {
            self.event(id, ev, data, ts);
        }
        Vec::new()
    }

    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }

    #[zbus(signal)]
    async fn layout_updated(emitter: &SignalEmitter<'_>, revision: u32, parent: i32) -> zbus::Result<()>;
}

pub struct TrayHandle {
    tx: mpsc::Sender<TrayState>,
}

impl TrayHandle {
    pub fn update(&self, state: TrayState) {
        let _ = self.tx.send(state);
    }
}

fn register_with_watcher(conn: &Connection, service_name: &str) {
    let r = conn.call_method(
        Some("org.kde.StatusNotifierWatcher"),
        "/StatusNotifierWatcher",
        Some("org.kde.StatusNotifierWatcher"),
        "RegisterStatusNotifierItem",
        &(service_name,),
    );
    if let Err(e) = r {
        logf!("WARNING StatusNotifierWatcher registration failed: {e}");
    }
}

/// Spawns the D-Bus StatusNotifierItem service in a background thread.
/// Returns `None` if no session D-Bus is available (e.g. headless CI).
pub fn spawn<F>(initial: TrayState, on_event: F) -> Option<TrayHandle>
where
    F: Fn(TrayEvent) + Send + Sync + 'static,
{
    let (tx, rx) = mpsc::channel::<TrayState>();
    let shared = Arc::new(Shared {
        state: Mutex::new(initial),
        revision: Mutex::new(1),
        activation_token: Mutex::new(None),
        on_event: Box::new(on_event),
    });
    let shared_bg = shared.clone();

    std::thread::Builder::new()
        .name("tray-dbus".into())
        .spawn(move || {
            let service_name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
            let Ok(conn) = zbus::blocking::connection::Builder::session()
                .and_then(|b| b.name(service_name.as_str()))
                .and_then(|b| b.serve_at("/StatusNotifierItem", SniService { shared: shared_bg.clone() }))
                .and_then(|b| b.serve_at("/MenuBar", DbusMenu { shared: shared_bg.clone() }))
                .and_then(|b| b.build())
            else {
                logf!("WARNING couldn't connect to session D-Bus for top-bar tray icon");
                return;
            };

            register_with_watcher(&conn, &service_name);

            // Re-register automatically if GNOME Shell / Plasma / Waybar restarts the watcher.
            let conn_watch = conn.clone();
            let svc_watch = service_name.clone();
            std::thread::Builder::new()
                .name("tray-watcher".into())
                .spawn(move || {
                    let rule = match zbus::MatchRule::builder()
                        .msg_type(zbus::message::Type::Signal)
                        .interface("org.freedesktop.DBus")
                        .and_then(|b| b.member("NameOwnerChanged"))
                        .and_then(|b| b.arg(0, "org.kde.StatusNotifierWatcher"))
                        .map(|b| b.build())
                    {
                        Ok(r) => r,
                        Err(_) => return,
                    };
                    let Ok(iter) = zbus::blocking::MessageIterator::for_match_rule(rule, &conn_watch, None) else {
                        return;
                    };
                    for msg in iter.flatten() {
                        if let Ok((_name, _old, new_owner)) =
                            msg.body().deserialize::<(String, String, String)>()
                            && !new_owner.is_empty()
                        {
                            logf!("StatusNotifierWatcher restarted; re-registering tray icon");
                            register_with_watcher(&conn_watch, &svc_watch);
                        }
                    }
                })
                .ok();

            let sni_iface = conn.object_server().interface::<_, SniService>("/StatusNotifierItem").ok();
            let menu_iface = conn.object_server().interface::<_, DbusMenu>("/MenuBar").ok();

            while let Ok(next) = rx.recv() {
                // Drain any queued updates so we only emit signals for the latest state.
                let mut latest = next;
                while let Ok(newer) = rx.try_recv() {
                    latest = newer;
                }
                let (icon_changed, label_changed, tip_changed, menu_changed, status_changed) = {
                    let mut st = shared_bg.state.lock().unwrap();
                    let ic = st.pixmaps != latest.pixmaps;
                    let lc = st.label != latest.label;
                    let tc = st.tooltip_title != latest.tooltip_title || st.tooltip_body != latest.tooltip_body;
                    let mc = st.card_open != latest.card_open;
                    let sc = st.visible != latest.visible;
                    *st = latest.clone();
                    (ic, lc, tc, mc, sc)
                };
                if let Some(ref iface) = sni_iface {
                    let em = iface.signal_emitter();
                    if status_changed {
                        let s = if latest.visible { "Active" } else { "Passive" };
                        let _ = zbus::block_on(SniService::new_status(em, s));
                    }
                    if icon_changed {
                        let _ = zbus::block_on(SniService::new_icon(em));
                    }
                    if label_changed {
                        let _ = zbus::block_on(SniService::x_ayatana_new_label(
                            em,
                            &latest.label,
                            "100% · 100%",
                        ));
                    }
                    if tip_changed {
                        let _ = zbus::block_on(SniService::new_tool_tip(em));
                    }
                }
                if menu_changed && let Some(ref iface) = menu_iface {
                    let rev = {
                        let mut r = shared_bg.revision.lock().unwrap();
                        *r = r.wrapping_add(1);
                        *r
                    };
                    let _ = zbus::block_on(DbusMenu::layout_updated(iface.signal_emitter(), rev, 0));
                }
            }
        })
        .ok()?;

    Some(TrayHandle { tx })
}
