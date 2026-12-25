import Clutter from 'gi://Clutter';
import Cogl from 'gi://Cogl';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Gio from 'gi://Gio';
import Meta from 'gi://Meta';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PanelMenu from 'resource:///org/gnome/shell/ui/panelMenu.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const BUS_NAME = 'dev.claudial.Service';
const OBJ_PATH = '/dev/claudial/Service';

const SERVICE_XML = `
<node>
  <interface name="dev.claudial.Service">
    <method name="RegisterShell">
      <arg type="b" name="active" direction="in"/>
    </method>
    <method name="GetTopBar">
      <arg type="s" name="label" direction="out"/>
      <arg type="d" name="pct" direction="out"/>
      <arg type="b" name="has_pct" direction="out"/>
      <arg type="y" name="level" direction="out"/>
      <arg type="b" name="stale" direction="out"/>
    </method>
    <method name="OpenCard">
      <arg type="d" name="scale" direction="in"/>
      <arg type="i" name="avail_h" direction="in"/>
      <arg type="s" name="path" direction="out"/>
      <arg type="i" name="w" direction="out"/>
      <arg type="i" name="h" direction="out"/>
      <arg type="i" name="pw" direction="out"/>
      <arg type="i" name="ph" direction="out"/>
      <arg type="i" name="stride" direction="out"/>
      <arg type="b" name="animating" direction="out"/>
    </method>
    <method name="RenderCard">
      <arg type="d" name="scale" direction="in"/>
      <arg type="s" name="path" direction="out"/>
      <arg type="i" name="w" direction="out"/>
      <arg type="i" name="h" direction="out"/>
      <arg type="i" name="pw" direction="out"/>
      <arg type="i" name="ph" direction="out"/>
      <arg type="i" name="stride" direction="out"/>
      <arg type="b" name="animating" direction="out"/>
    </method>
    <method name="HoverCard">
      <arg type="d" name="x" direction="in"/>
      <arg type="d" name="y" direction="in"/>
      <arg type="d" name="scale" direction="in"/>
      <arg type="b" name="changed" direction="out"/>
      <arg type="s" name="path" direction="out"/>
      <arg type="i" name="w" direction="out"/>
      <arg type="i" name="h" direction="out"/>
      <arg type="i" name="pw" direction="out"/>
      <arg type="i" name="ph" direction="out"/>
      <arg type="i" name="stride" direction="out"/>
      <arg type="s" name="tooltip" direction="out"/>
      <arg type="b" name="clickable" direction="out"/>
    </method>
    <method name="LeaveCard">
      <arg type="d" name="scale" direction="in"/>
      <arg type="b" name="changed" direction="out"/>
      <arg type="s" name="path" direction="out"/>
      <arg type="i" name="w" direction="out"/>
      <arg type="i" name="h" direction="out"/>
      <arg type="i" name="pw" direction="out"/>
      <arg type="i" name="ph" direction="out"/>
      <arg type="i" name="stride" direction="out"/>
    </method>
    <method name="ClickCard">
      <arg type="d" name="x" direction="in"/>
      <arg type="d" name="y" direction="in"/>
      <arg type="d" name="scale" direction="in"/>
      <arg type="s" name="action" direction="out"/>
      <arg type="s" name="path" direction="out"/>
      <arg type="i" name="w" direction="out"/>
      <arg type="i" name="h" direction="out"/>
      <arg type="i" name="pw" direction="out"/>
      <arg type="i" name="ph" direction="out"/>
      <arg type="i" name="stride" direction="out"/>
      <arg type="b" name="animating" direction="out"/>
    </method>
    <method name="CloseCard"/>
    <method name="Refresh"/>
    <method name="OpenFolder"/>
    <method name="Quit"/>
    <signal name="TopBarChanged"/>
    <signal name="CardChanged"/>
    <signal name="TogglePopover"/>
  </interface>
</node>
`;

const ServiceProxy = Gio.DBusProxy.makeProxyWrapper(SERVICE_XML);

const ClaudialIndicator = GObject.registerClass(
class ClaudialIndicator extends PanelMenu.Button {
    _init() {
        super._init(0.5, 'Claudial', false);

        this._proxy = null;
        this._sigIds = [];
        this._animId = 0;
        this._hoverInFlight = false;
        this._pendingHover = null;
        this._showingQuickMenu = false;
        this._topBar = {label: '', pct: 0, hasPct: false, level: 0, stale: false};
        this._cardW = 360;
        this._cardH = 400;

        // Top-bar widget: Cairo ring + live % text
        this._panelBox = new St.BoxLayout({
            style_class: 'claudial-panel-box',
            y_align: Clutter.ActorAlign.CENTER,
        });

        const sf = this._scaleFactor();
        this._ring = new St.DrawingArea({
            width: Math.round(18 * sf),
            height: Math.round(18 * sf),
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._ring.connect('repaint', area => this._drawRing(area));

        this._themeCtx = St.ThemeContext.get_for_stage(global.stage);
        this._scaleSigId = this._themeCtx.connect('notify::scale-factor', () => {
            const s = this._scaleFactor();
            this._ring.set_size(Math.round(18 * s), Math.round(18 * s));
            this._ring.queue_repaint();
            if (this.menu.isOpen && !this._showingQuickMenu)
                this._renderCard();
        });

        this._label = new St.Label({
            text: '',
            style_class: 'claudial-panel-label',
            y_align: Clutter.ActorAlign.CENTER,
        });

        this._panelBox.add_child(this._ring);
        this._panelBox.add_child(this._label);
        this.add_child(this._panelBox);

        // Style the anchored drop-down popover cleanly
        this.menu.actor.add_style_class_name('claudial-popover');

        // Main card surface inside the anchored popover
        this._cardItem = new PopupMenu.PopupBaseMenuItem({
            reactive: false,
            can_focus: false,
            style_class: 'claudial-popover-item',
        });

        this._cardContainer = new St.Widget({
            layout_manager: new Clutter.BinLayout(),
            reactive: true,
        });

        this._cardActor = new St.Widget({
            width: 360,
            height: 400,
            reactive: true,
        });

        this._tooltip = new St.Label({
            text: '',
            style_class: 'claudial-tooltip',
            visible: false,
            x_align: Clutter.ActorAlign.START,
            y_align: Clutter.ActorAlign.START,
        });
        this._tooltip.clutter_text.line_wrap = true;

        this._cardContainer.add_child(this._cardActor);
        this._cardContainer.add_child(this._tooltip);
        this._cardItem.add_child(this._cardContainer);

        // Quick-actions section (shown on right-click of the top-bar icon or card)
        this._quickSection = new PopupMenu.PopupMenuSection();
        this._quickSection.addAction('Refresh now', () => {
            this.menu.close();
            this._callSimple('Refresh');
        });
        this._quickSection.addAction('Open data folder', () => {
            this.menu.close();
            this._callSimple('OpenFolder');
        });
        this._quickSection.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        this._quickSection.addAction('Quit Claudial', () => {
            this.menu.close();
            this._callSimple('Quit');
        });

        this.menu.addMenuItem(this._cardItem);
        this.menu.addMenuItem(this._quickSection);
        this._quickSection.actor.visible = false;

        // The card draws its own background, so the theme's menu background would show as
        // a frame around it (white in Ubuntu's light theme). The quick menu still needs it.
        const syncCardClass = () => {
            if (this._cardItem.visible)
                this.menu.actor.add_style_class_name('claudial-card');
            else
                this.menu.actor.remove_style_class_name('claudial-card');
        };
        this._cardItem.connect('notify::visible', syncCardClass);
        syncCardClass();

        // Wire pointer & keyboard events on the card
        this._cardActor.connect('motion-event', (_a, ev) => {
            const [lx, ly] = this._localCoords(ev);
            this._queueHover(lx, ly);
            return Clutter.EVENT_PROPAGATE;
        });
        this._cardActor.connect('leave-event', () => {
            this._pendingHover = null;
            this._hideTooltip();
            this._setCursor(false);
            this._sendLeave();
            return Clutter.EVENT_PROPAGATE;
        });
        this._cardActor.connect('button-press-event', (_a, ev) => {
            const btn = ev.get_button();
            if (btn === Clutter.BUTTON_SECONDARY) {
                this._switchToQuickMenu();
                return Clutter.EVENT_STOP;
            }
            if (btn === Clutter.BUTTON_PRIMARY) {
                const [lx, ly] = this._localCoords(ev);
                this._sendClick(lx, ly);
                return Clutter.EVENT_STOP;
            }
            return Clutter.EVENT_PROPAGATE;
        });

        this.menu.actor.connect('key-press-event', (_a, ev) => {
            const sym = ev.get_key_symbol();
            const state = ev.get_state();
            if ((state & Clutter.ModifierType.CONTROL_MASK) &&
                (sym === Clutter.KEY_r || sym === Clutter.KEY_R)) {
                this._callSimple('Refresh');
                return Clutter.EVENT_STOP;
            }
            return Clutter.EVENT_PROPAGATE;
        });

        this.menu.connect('open-state-changed', (_menu, isOpen) => {
            if (isOpen) {
                if (!this._showingQuickMenu) {
                    this._cardItem.visible = true;
                    this._quickSection.actor.visible = false;
                    this._openCard();
                }
            } else {
                this._stopAnim();
                this._hideTooltip();
                this._setCursor(false);
                this._showingQuickMenu = false;
                this._cardItem.visible = true;
                this._quickSection.actor.visible = false;
                this._callSimple('CloseCard');
            }
        });

        // GNOME 50+ handles clicks with a gesture that toggles the menu for any mouse
        // button, and no longer has a vfunc_event to override. Use our own instead.
        if (this._clickGesture) {
            this._clickGesture.set_enabled(false);
            const click = new Clutter.ClickGesture();
            click.set_recognize_on_press(true);
            click.connect('recognize', () => {
                if (!this._handlePress(click.get_button()))
                    this.menu.toggle();
            });
            this.add_action(click);
        }

        // Hidden until the Claudial daemon is running on D-Bus
        this.visible = false;
    }

    // Left-click opens the card directly and right-click opens the quick menu
    // (Refresh / Open data folder / Quit). Returns true if the press needs nothing more.
    _handlePress(btn) {
        if (btn === Clutter.BUTTON_SECONDARY) {
            if (this.menu.isOpen && this._showingQuickMenu) {
                this.menu.close();
            } else {
                this._showingQuickMenu = true;
                this._cardItem.visible = false;
                this._quickSection.actor.visible = true;
                if (!this.menu.isOpen)
                    this.menu.open(true);
            }
            return true;
        }
        if (btn === Clutter.BUTTON_PRIMARY) {
            if (this.menu.isOpen && this._showingQuickMenu) {
                this._showingQuickMenu = false;
                this._cardItem.visible = true;
                this._quickSection.actor.visible = false;
                this._openCard();
                return true;
            }
            this._showingQuickMenu = false;
            this._cardItem.visible = true;
            this._quickSection.actor.visible = false;
        }
        return false;
    }

    // GNOME 45-49 only; newer versions use the click gesture set up in _init().
    vfunc_event(event) {
        if (this._clickGesture)
            return Clutter.EVENT_PROPAGATE;
        if (event.type() === Clutter.EventType.BUTTON_PRESS &&
            this._handlePress(event.get_button()))
            return Clutter.EVENT_STOP;
        return super.vfunc_event(event);
    }

    _switchToQuickMenu() {
        this._stopAnim();
        this._hideTooltip();
        this._showingQuickMenu = true;
        this._cardItem.visible = false;
        this._quickSection.actor.visible = true;
    }

    _scaleFactor() {
        const ctx = St.ThemeContext.get_for_stage(global.stage);
        return Math.max(1.0, ctx.scale_factor || 1.0);
    }

    _renderScale() {
        const ls = this._scaleFactor();
        let rs = 1.0;
        try {
            if (this._cardActor?.get_resource_scale)
                rs = Math.max(rs, this._cardActor.get_resource_scale() || 1.0);
        } catch {
            // Ignore
        }
        try {
            const mon = Main.layoutManager.primaryMonitor;
            if (mon?.geometry_scale)
                rs = Math.max(rs, mon.geometry_scale);
        } catch {
            // Ignore
        }
        return Math.max(ls, rs);
    }

    _availHeight() {
        const mon = Main.layoutManager.primaryMonitor;
        return mon ? Math.max(400, Math.round((mon.height / this._scaleFactor()) - 80)) : 800;
    }

    _localCoords(ev) {
        const [sx, sy] = ev.get_coords();
        const [ok, lx, ly] = this._cardActor.transform_stage_point(sx, sy);
        if (!ok)
            return [-1, -1];
        const sf = this._scaleFactor();
        // Convert physical stage offsets inside the actor to logical 360px card coordinates
        return [lx / sf, ly / sf];
    }

    _setCursor(clickable) {
        try {
            if (global.display?.set_cursor) {
                const cursor = clickable ? MetaCursor(true) : MetaCursor(false);
                if (cursor !== null)
                    global.display.set_cursor(cursor);
            }
        } catch {
            // Cursor API varies across GNOME versions; non-critical.
        }
    }

    _drawRing(area) {
        const cr = area.get_context();
        const [w, h] = area.get_surface_size();
        const s = Math.min(w, h);
        const cx = w / 2;
        const cy = h / 2;
        const lw = Math.max(2.0, s * 0.145);
        const r = s / 2 - lw / 2 - s * 0.06;
        const {pct, hasPct, level, stale} = this._topBar;

        // Track ring
        cr.newSubPath();
        cr.arc(cx, cy, r, 0, Math.PI * 2);
        if (stale)
            cr.setSourceRGBA(0.65, 0.67, 0.72, 0.40);
        else
            cr.setSourceRGBA(1.0, 1.0, 1.0, 0.28);
        cr.setLineWidth(lw);
        cr.stroke();

        // Active arc from 12 o'clock clockwise
        if (hasPct && pct > 0) {
            const frac = Math.min(pct, 100) / 100;
            cr.newSubPath();
            if (frac >= 0.999)
                cr.arc(cx, cy, r, 0, Math.PI * 2);
            else
                cr.arc(cx, cy, r, -Math.PI / 2, -Math.PI / 2 + frac * Math.PI * 2);

            if (stale)
                cr.setSourceRGBA(0.60, 0.62, 0.67, 1.0);
            else if (level === 2)
                cr.setSourceRGBA(0.94, 0.27, 0.27, 1.0); // red (>=90%)
            else if (level === 1)
                cr.setSourceRGBA(0.96, 0.62, 0.04, 1.0); // amber (>=75%)
            else
                cr.setSourceRGBA(0.31, 0.86, 0.69, 1.0); // calm teal

            cr.setLineWidth(lw);
            cr.setLineCap(1); // Cairo.LineCap.ROUND
            cr.stroke();
        }

        // Amber stale dot
        if (stale) {
            const dr = Math.max(2.4, s * 0.17);
            const dx = w - dr - s * 0.04;
            const dy = dr + s * 0.04;
            cr.newSubPath();
            cr.arc(dx, dy, dr + 1.0, 0, Math.PI * 2);
            cr.setSourceRGBA(0.08, 0.09, 0.12, 0.9);
            cr.fill();

            cr.newSubPath();
            cr.arc(dx, dy, dr, 0, Math.PI * 2);
            cr.setSourceRGBA(0.96, 0.62, 0.04, 1.0);
            cr.fill();
        }

        cr.$dispose();
    }

    connectDaemon() {
        this.disconnectDaemon(false);
        try {
            this._proxy = new ServiceProxy(
                Gio.DBus.session,
                BUS_NAME,
                OBJ_PATH,
                (proxy, error) => {
                    if (error || !this._proxy)
                        return;
                    this._sigIds.push(proxy.connectSignal('TopBarChanged', () => this._refreshTopBar()));
                    this._sigIds.push(proxy.connectSignal('CardChanged', () => {
                        if (this.menu.isOpen && !this._showingQuickMenu)
                            this._renderCard();
                    }));
                    this._sigIds.push(proxy.connectSignal('TogglePopover', () => {
                        if (this.menu.isOpen) {
                            this.menu.close();
                        } else {
                            this._showingQuickMenu = false;
                            this._cardItem.visible = true;
                            this._quickSection.actor.visible = false;
                            this.menu.open(true);
                        }
                    }));
                    proxy.RegisterShellRemote(true, () => {});
                    this.visible = true;
                    this._refreshTopBar();
                }
            );
        } catch (e) {
            console.error(`Claudial extension: failed to connect proxy: ${e}`);
        }
    }

    disconnectDaemon(notifyDaemon) {
        this._stopAnim();
        if (this._proxy) {
            if (notifyDaemon) {
                try {
                    this._proxy.RegisterShellSync(false);
                } catch {
                    // Daemon may already have exited.
                }
            }
            for (const id of this._sigIds)
                this._proxy.disconnectSignal(id);
            this._sigIds = [];
            this._proxy = null;
        }
        if (this.menu.isOpen)
            this.menu.close();
        this.visible = false;
    }

    _callSimple(method) {
        if (!this._proxy)
            return;
        try {
            this._proxy[`${method}Remote`](() => {});
        } catch {
            // Ignore transient D-Bus errors.
        }
    }

    _refreshTopBar() {
        if (!this._proxy)
            return;
        this._proxy.GetTopBarRemote((res, err) => {
            if (err || !res)
                return;
            const [label, pct, hasPct, level, stale] = res;
            this._topBar = {label, pct, hasPct, level, stale};
            this._label.set_text(label);
            this._label.visible = label.length > 0;
            this._ring.queue_repaint();
        });
    }

    _applyFrame(path, w, h, pw, ph, stride) {
        if (!path || pw <= 0 || ph <= 0)
            return;
        try {
            const [ok, raw] = GLib.file_get_contents(path);
            if (!ok || !raw)
                return;
            const bytes = GLib.Bytes.new(raw);
            const sf = this._scaleFactor();
            const imageContent = new St.ImageContent({
                preferredWidth: pw,
                preferredHeight: ph,
            });
            const coglContext = [];
            const mutterBackend = global.stage?.context?.get_backend?.();
            if (imageContent.set_bytes.length === 6 && mutterBackend?.get_cogl_context)
                coglContext.push(mutterBackend.get_cogl_context());
            imageContent.set_bytes(
                ...coglContext,
                bytes,
                Cogl.PixelFormat.BGRA_8888_PRE,
                pw,
                ph,
                stride
            );
            this._cardW = w;
            this._cardH = h;
            this._cardActor.set({
                content: imageContent,
                width: Math.round(w * sf),
                height: Math.round(h * sf),
                contentGravity: Clutter.ContentGravity.RESIZE_FILL,
            });
        } catch (e) {
            console.error(`Claudial extension: frame upload failed: ${e}`);
        }
    }

    _openCard() {
        if (!this._proxy)
            return;
        const rs = this._renderScale();
        this._proxy.OpenCardRemote(rs, this._availHeight(), (res, err) => {
            if (err || !res)
                return;
            const [path, w, h, pw, ph, stride, animating] = res;
            this._applyFrame(path, w, h, pw, ph, stride);
            if (animating)
                this._startAnim();
            else
                this._stopAnim();
        });
    }

    _renderCard() {
        if (!this._proxy)
            return;
        const rs = this._renderScale();
        this._proxy.RenderCardRemote(rs, (res, err) => {
            if (err || !res)
                return;
            const [path, w, h, pw, ph, stride, animating] = res;
            this._applyFrame(path, w, h, pw, ph, stride);
            if (animating)
                this._startAnim();
            else
                this._stopAnim();
        });
    }

    _startAnim() {
        if (this._animId)
            return;
        this._animId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 16, () => {
            if (!this.menu.isOpen || this._showingQuickMenu || !this._proxy) {
                this._animId = 0;
                return GLib.SOURCE_REMOVE;
            }
            this._renderCard();
            return GLib.SOURCE_CONTINUE;
        });
    }

    _stopAnim() {
        if (this._animId) {
            GLib.source_remove(this._animId);
            this._animId = 0;
        }
    }

    _queueHover(x, y) {
        if (!this._proxy || this._showingQuickMenu)
            return;
        if (this._hoverInFlight) {
            this._pendingHover = [x, y];
            return;
        }
        this._hoverInFlight = true;
        const rs = this._renderScale();
        this._proxy.HoverCardRemote(x, y, rs, (res, err) => {
            this._hoverInFlight = false;
            if (!err && res && this.menu.isOpen && !this._showingQuickMenu) {
                const [changed, path, w, h, pw, ph, stride, tooltip, clickable] = res;
                if (changed)
                    this._applyFrame(path, w, h, pw, ph, stride);
                this._setCursor(clickable);
                if (tooltip && tooltip.length > 0)
                    this._showTooltip(tooltip, x, y);
                else
                    this._hideTooltip();
            }
            if (this._pendingHover) {
                const [nx, ny] = this._pendingHover;
                this._pendingHover = null;
                this._queueHover(nx, ny);
            }
        });
    }

    _sendLeave() {
        if (!this._proxy)
            return;
        const rs = this._renderScale();
        this._proxy.LeaveCardRemote(rs, (res, err) => {
            if (!err && res && this.menu.isOpen && !this._showingQuickMenu) {
                const [changed, path, w, h, pw, ph, stride] = res;
                if (changed)
                    this._applyFrame(path, w, h, pw, ph, stride);
            }
        });
    }

    _sendClick(x, y) {
        if (!this._proxy)
            return;
        const rs = this._renderScale();
        this._proxy.ClickCardRemote(x, y, rs, (res, err) => {
            if (err || !res)
                return;
            const [action, path, w, h, pw, ph, stride, animating] = res;
            if (action === 'quit' || action === 'close') {
                this.menu.close();
                return;
            }
            this._applyFrame(path, w, h, pw, ph, stride);
            if (animating)
                this._startAnim();
            else
                this._stopAnim();
        });
    }

    _showTooltip(text, lx, ly) {
        const sf = this._scaleFactor();
        this._tooltip.set_text(text);
        this._tooltip.visible = true;
        const tx = Math.max(8, Math.min(this._cardW - 318, lx - 20)) * sf;
        const ty = Math.max(8, ly - 58) * sf;
        this._tooltip.set_translation(Math.round(tx), Math.round(ty), 0);
    }

    _hideTooltip() {
        this._tooltip.visible = false;
    }

    destroy() {
        if (this._scaleSigId && this._themeCtx) {
            this._themeCtx.disconnect(this._scaleSigId);
            this._scaleSigId = 0;
        }
        this.disconnectDaemon(true);
        super.destroy();
    }
});

function MetaCursor(pointer) {
    if (Meta?.Cursor)
        return pointer ? Meta.Cursor.POINTING_HAND : Meta.Cursor.DEFAULT;
    return null;
}

export default class ClaudialExtension extends Extension {
    enable() {
        this._indicator = new ClaudialIndicator();
        Main.panel.addToStatusArea('claudial', this._indicator, 1, 'right');

        this._watchId = Gio.bus_watch_name(
            Gio.BusType.SESSION,
            BUS_NAME,
            Gio.BusNameWatcherFlags.NONE,
            () => this._indicator?.connectDaemon(),
            () => this._indicator?.disconnectDaemon(false)
        );
    }

    disable() {
        if (this._watchId) {
            Gio.bus_unwatch_name(this._watchId);
            this._watchId = 0;
        }
        if (this._indicator) {
            this._indicator.destroy();
            this._indicator = null;
        }
    }
}
