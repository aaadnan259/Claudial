import AppKit
import SwiftUI
import UsageCore

/// Settings, replacing the card body as on Windows. Only settings that work on the Mac
/// are listed.
struct SettingsPanel: View {
    @ObservedObject var store: UsageStore
    let t: CardTheme
    /// On a small screen the rows scroll within this height; nil shows them all.
    let maxRowsHeight: CGFloat?
    let done: () -> Void
    @State private var rowsHeight: CGFloat = 0

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let maxRowsHeight {
                ScrollView(.vertical) {
                    rows.background(GeometryReader { g in
                        Color.clear
                            .onAppear { rowsHeight = g.size.height }
                            .onChange(of: g.size.height) { _, h in rowsHeight = h }
                    })
                }
                .frame(height: rowsHeight > 0 ? min(rowsHeight, maxRowsHeight) : maxRowsHeight)
            } else {
                rows
            }
            if !store.plainDemo {
                Text("Sign-in: \(signInText) · version \(AppInfo.version)\(store.demo ? " (demo)" : "")")
                    .font(.card(11)).foregroundStyle(t.faint).padding(.top, 10)
            }
            HStack(spacing: 8) {
                FooterButton(t: t, title: "Done", color: t.fg, action: done)
                FooterButton(t: t, title: "Data folder", color: t.fg) { NSWorkspace.shared.open(Paths.dataDir) }
                FooterButton(t: t, title: "Quit", color: t.crit.a) { NSApp.terminate(nil) }
            }
            .padding(.top, 14)
        }
        .frame(width: Card.cw, alignment: .leading)
        .onAppear {
            store.refreshLoginItem()
            store.refreshNotifications()
        }
    }

    private var rows: some View {
        VStack(alignment: .leading, spacing: 0) {
            row("Theme") {
                segments(\.theme, [(.auto, "Auto"), (.dark, "Dark"), (.light, "Light")])
            }
            row("App icon") {
                segments(\.iconTheme, [(.dark, "Dark"), (.light, "Light")])
            }
            launchAtLogin
            alerts
            row("Weekly % in the menu bar") { toggle(\.menuBarShowsWeekly, "Weekly % in the menu bar") }
            row("Per-model weekly limits", "When your plan has them") { toggle(\.showModelLimits, "Per-model weekly limits") }
            row("Refresh limits every") {
                segments(\.limitsRefreshSeconds, AppSettings.refreshChoices.map { ($0, $0 < 60 ? "\($0)s" : "\($0 / 60)m") })
            }
        }
    }

    /// The same three switches as on Windows. Until macOS allows notifications they're
    /// dimmed, under a row that says what to do; the saved choices stay as they are.
    @ViewBuilder private var alerts: some View {
        let permission = NotificationRow(store.notifications, blocker: LoginItem.blocker)
        if let permission {
            let waiting = store.requestingNotifications
            row("Notifications", waiting ? "Check the macOS prompt at the top right" : permission.note) {
                if let title = permission.button {
                    PermissionButton(t: t, title: title, disabled: waiting) { store.allowNotifications() }
                        .accessibilityLabel("\(title) notifications")
                }
            }
        }
        Group {
            row("Alerts at 75% and 90%", "Session and weekly limits") {
                let on = !store.settings.alertThresholds.isEmpty
                switchControl(on: on, label: "Alerts at 75% and 90%") {
                    store.update { $0.alertThresholds = on ? [] : AppSettings().alertThresholds }
                }
            }
            row("Alert when a limit resets") { toggle(\.alertOnReset, "Alert when a limit resets") }
            row("Alert when on pace to hit the limit", "Within the next 30 minutes") {
                toggle(\.alertOnForecast, "Alert when on pace to hit the limit")
            }
        }
        .disabled(permission != nil)
        .opacity(permission == nil ? 1 : 0.4)
    }

    private var launchAtLogin: some View {
        let blocker = store.demo ? nil : LoginItem.blocker
        let on = store.loginItem == .on || store.loginItem == .needsApproval
        return row("Launch at login", loginItemNote(store.loginItem, blocker: blocker)) {
            switchControl(on: on, label: "Launch at login") { store.setLaunchAtLogin(!on) }
                .disabled(blocker != nil)
                .opacity(blocker == nil ? 1 : 0.4)
        }
        .onTapGesture { if store.loginItem == .needsApproval { LoginItem.openSystemSettings() } }
    }

    private var signInText: String {
        if store.demo { return "demo data" }
        switch store.model.status {
        case .setup, .signin: return "not found"
        case .denied: return "Keychain access denied"
        case .expired: return "expired"
        default: return store.credentialSource == .none ? "—" : "found in \(store.credentialSource.rawValue)"
        }
    }

    private func row<C: View>(_ label: String, _ desc: String? = nil, @ViewBuilder control: () -> C) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                VStack(alignment: .leading, spacing: 1) {
                    Text(label).font(.card(13))
                    if let desc { Text(desc).font(.card(11)).foregroundStyle(t.sub) }
                }
                Spacer(minLength: 0)
                control()
            }
            .frame(minHeight: 28)
            .padding(.vertical, 10)
            Rectangle().fill(t.line).frame(height: 1)
        }
    }

    private func toggle(_ kp: WritableKeyPath<AppSettings, Bool>, _ label: String) -> some View {
        let on = store.settings[keyPath: kp]
        return switchControl(on: on, label: label) { store.update { $0[keyPath: kp] = !on } }
    }

    private func switchControl(on: Bool, label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            ZStack(alignment: on ? .trailing : .leading) {
                Capsule().fill(on ? AnyShapeStyle(LinearGradient(colors: [t.ok.a, t.ok.b], startPoint: .leading, endPoint: .trailing))
                                  : AnyShapeStyle(t.track))
                Circle().fill(on ? Color.white : t.fg).frame(width: 16, height: 16).padding(.horizontal, 3)
            }
            .frame(width: 38, height: 22)
            .animation(.easeOut(duration: 0.15), value: on)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityValue(on ? "on" : "off")
    }

    private func segments<V: Equatable>(_ kp: WritableKeyPath<AppSettings, V>, _ options: [(V, String)]) -> some View {
        HStack(spacing: 0) {
            ForEach(Array(options.enumerated()), id: \.offset) { _, option in
                let selected = store.settings[keyPath: kp] == option.0
                Button { store.update { $0[keyPath: kp] = option.0 } } label: {
                    Text(option.1).font(.card(12, selected ? .semibold : .regular))
                        .foregroundStyle(selected ? t.fg : t.sub)
                        .lineLimit(1).fixedSize()
                        .padding(.horizontal, 10).frame(height: 24)
                        .background(RoundedRectangle(cornerRadius: 7).fill(selected ? t.track : .clear))
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(selected ? .isSelected : [])
            }
        }
        .padding(2)
        .background(RoundedRectangle(cornerRadius: 9).fill(t.chip))
        .fixedSize()
    }

    /// "Allow…" / "Open…" beside the Notifications row; dimmed while macOS's question is open.
    private struct PermissionButton: View {
        let t: CardTheme
        let title: String
        let disabled: Bool
        let action: () -> Void
        @State private var hover = false

        var body: some View {
            Button(action: action) {
                Text(title).font(.card(12, .semibold)).foregroundStyle(t.fg)
                    .padding(.horizontal, 12).frame(height: 28)
                    .background(RoundedRectangle(cornerRadius: 9).fill(hover && !disabled ? t.track : t.chip))
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(disabled)
            .opacity(disabled ? 0.5 : 1)
            .onHover { hover = $0 }
        }
    }

    private struct FooterButton: View {
        let t: CardTheme
        let title: String
        let color: Color
        let action: () -> Void
        @State private var hover = false

        var body: some View {
            Button(action: action) {
                Text(title).font(.card(12.5, .semibold)).foregroundStyle(color)
                    .frame(width: (Card.cw - 16) / 3, height: 33)
                    .background(RoundedRectangle(cornerRadius: 10).fill(hover ? t.track : t.chip))
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .onHover { hover = $0 }
        }
    }
}
