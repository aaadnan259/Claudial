import AppKit
import SwiftUI
import UsageCore

/// Details card: header, limits (rings or bars), pace forecast, 5-hour timeline,
/// Claude Code activity, footer, and settings panel.
struct CardView: View {
    @ObservedObject var store: UsageStore
    /// Still image: everything drawn at its final value, on an opaque background.
    var snapshot = false
    var settingsInitiallyOpen = false

    @Environment(\.colorScheme) private var scheme
    @State private var settingsOpen = false
    @State private var open = false
    /// 0 → 1 after the card opens or the view switches: arcs, bars, numbers and line.
    @State private var sweep = false

    private var m: UsageModel { store.model }
    private var t: CardTheme { scheme == .dark ? .darkTheme : .lightTheme }
    private var stale: Bool { m.fresh.state == .stale }
    private var shown: Bool { snapshot || sweep }
    private var showSettings: Bool { settingsOpen || (snapshot && settingsInitiallyOpen) }
    /// Leave out the activity section when the whole card wouldn't fit on the screen.
    private var compact: Bool {
        !snapshot && CompactCard.isCompact(screenHeight: screenHeight, override: screenOverride)
    }
    private var settingsRowsHeight: CGFloat? {
        snapshot ? nil : CompactCard.settingsRowsHeight(screenHeight: screenHeight, override: screenOverride).map { CGFloat($0) }
    }
    private var screenHeight: Double? { NSScreen.main.map { Double($0.visibleFrame.height) } }
    private var screenOverride: String? { ProcessInfo.processInfo.environment["CUW_SCREEN_HEIGHT"] }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            Spacer().frame(height: 14)
            if showSettings {
                SettingsPanel(store: store, t: t, maxRowsHeight: settingsRowsHeight) { settingsOpen = false }
            } else {
                content
            }
        }
        .padding(.horizontal, Card.padX)
        .padding(.top, Card.padTop)
        .padding(.bottom, Card.padBottom)
        .frame(width: Card.width, alignment: .leading)
        .fixedSize(horizontal: false, vertical: true)
        .foregroundStyle(t.fg)
        .background(background)
        .overlayPreferenceValue(HeatTipKey.self) { HeatTipLayer(tip: $0) }
        .coordinateSpace(name: Card.space)
        .contextMenu {
            Button("Refresh Now") { store.refreshNow() }
            Button("Open Data Folder") { NSWorkspace.shared.open(Paths.dataDir) }
            Divider()
            Button("Quit Claudial") { NSApp.terminate(nil) }
        }
        .background(WindowVisibility { visible in visibilityChanged(visible) })
        .background(EscToClose())
        .onAppear { if settingsInitiallyOpen { settingsOpen = true } }
    }

    private func visibilityChanged(_ visible: Bool) {
        guard visible != open else { return }
        open = visible
        if visible {
            store.popoverDidOpen()
            replay()
        } else {
            store.popoverDidClose()
            settingsOpen = false
            sweep = false
        }
    }

    private func replay() {
        var instant = Transaction()
        instant.disablesAnimations = true
        withTransaction(instant) { sweep = false }
        DispatchQueue.main.async { sweep = true }
    }

    private var background: some View {
        GeometryReader { g in
            let w = g.size.width, h = g.size.height
            ZStack {
                if snapshot { t.body }
                // CSS-style 155° gradient
                LinearGradient(colors: [t.tintA, t.tintB],
                               startPoint: UnitPoint(x: 0.30, y: 0), endPoint: UnitPoint(x: 0.70, y: 1))
                EllipticalGradient(stops: [.init(color: t.sheen, location: 0), .init(color: t.sheen.opacity(0), location: 0.6)])
                    .frame(width: 2.4 * w, height: 1.2 * h)
                    .position(x: 0.15 * w, y: -0.1 * h)
            }
            .frame(width: w, height: h)
            .clipped()
        }
    }

    // MARK: header

    private var header: some View {
        HStack(spacing: 0) {
            Spark(color: t.brand).frame(width: 20, height: 20)
            Text("Claudial").font(.card(16.5, .bold)).padding(.leading, 9)
            if let plan = m.plan {
                chip(plan).padding(.leading, 9)
            }
            if store.demo && !snapshot && !store.plainDemo {
                chip("Demo").foregroundStyle(t.brand).padding(.leading, 6)
            }
            Spacer(minLength: 0)
            HeaderButton(t: t, active: false, label: store.cardView == "bars" ? "Show rings" : "Show bars") {
                store.toggleCardView()
                settingsOpen = false
                replay()
            } icon: { color in
                ViewIcon(showsRing: store.cardView == "bars", color: color)
            }
            HeaderButton(t: t, active: showSettings, label: "Settings") {
                settingsOpen.toggle()
            } icon: { color in
                GearIcon(color: color)
            }
            .padding(.leading, 9)
        }
        .frame(height: 30)
    }

    private func chip(_ s: String) -> some View {
        Text(s).font(.card(11, .semibold)).foregroundStyle(t.sub)
            .padding(.horizontal, 8).frame(height: 18.5)
            .background(Capsule().fill(t.chip))
    }

    // MARK: content

    @ViewBuilder private var content: some View {
        if m.rows.isEmpty {
            emptyState
        } else {
            limits
                .opacity(stale ? 0.5 : 1)
        }
        if let f = m.forecast {
            ForecastLine(t: t, forecast: f).padding(.top, 12)
        }
        if let tl = m.timeline {
            TimelineChart(t: t, timeline: tl, fresh: m.fresh.state == .fresh, shown: shown, animate: open)
                .padding(.top, 16)
        }
        if !compact {
            ActivitySection(t: t, stats: store.stats)
        }
        footer.padding(.top, 14)
    }

    @ViewBuilder private var limits: some View {
        let main = m.rows.filter { $0.key == "five_hour" || $0.key == "seven_day" }
        let extra = m.rows.filter { $0.key != "five_hour" && $0.key != "seven_day" }
        VStack(spacing: 0) {
            if store.cardView == "bars" {
                ForEach(m.rows) { BarRow(t: t, row: $0, stale: stale, shown: shown) }
            } else {
                HStack(spacing: 0) {
                    ForEach(main) { row in
                        RingBox(t: t, row: row, stale: stale, shown: shown, animate: open)
                            .frame(maxWidth: .infinity)
                    }
                }
                ForEach(extra) { BarRow(t: t, row: $0, stale: stale, shown: shown) }
            }
        }
    }

    private var emptyState: some View {
        let screen = emptyScreen(status: m.status, error: m.error)
        return VStack(alignment: .leading, spacing: 0) {
            Text(screen.title).font(.card(14, .semibold)).frame(height: 19)
            if !screen.body.isEmpty {
                Text(screen.body)
                    .font(.card(12.5)).foregroundStyle(t.sub).lineSpacing(3)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.top, 4)
            }
            if !screen.buttons.isEmpty {
                HStack(spacing: 8) {
                    ForEach(screen.buttons, id: \.self) { button in
                        WideButton(t: t, title: button.rawValue) {
                            switch button {
                            case .checkAgain: store.refreshNow()
                            case .setupGuide: NSWorkspace.shared.open(setupGuideURL)
                            }
                        }
                    }
                }
                .padding(.top, 12)
            }
        }
        .frame(width: Card.cw, alignment: .leading)
        .padding(.top, 6)
    }

    // MARK: footer

    private var footer: some View {
        let fresh = m.fresh.state == .fresh
        let dot = fresh ? t.ok : t.warn
        return HStack(spacing: 0) {
            RefreshLabel(t: t, text: footerText, short: stale ? m.fresh.reason : footerText,
                         color: stale ? t.warn.b : t.sub, busy: store.isRefreshing,
                         help: stale ? "\(footerText). Showing the last known values until the next successful update. Click to refresh."
                                     : "Click to refresh now") { store.refreshNow() }
            Spacer(minLength: 6)
            Circle().fill(dot.b).frame(width: 6, height: 6)
                .background(Circle().fill(dot.glow.opacity(0.35)).frame(width: 12, height: 12))
                .padding(.trailing, 6)
            Text("every \(m.intervalLabel)").font(.card(11)).foregroundStyle(t.sub)
        }
        .frame(height: 15)
    }

    private var footerText: String {
        if stale { return "\(m.fresh.label) · \(m.fresh.reason)" }
        if m.fresh.label.isEmpty { return store.isRefreshing ? "Updating…" : " " }
        return m.fresh.label
    }
}

/// A button under a first-run screen, sharing the width with its neighbour.
private struct WideButton: View {
    let t: CardTheme
    let title: String
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            Text(title).font(.card(12.5, .semibold))
                .frame(maxWidth: .infinity).frame(height: 33)
                .background(RoundedRectangle(cornerRadius: 10).fill(hover ? t.track : t.chip))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
    }
}

/// The freshness text and a ↻ button, as one click target. The Windows card has no ↻
/// (its pill's menu refreshes); the Mac has no pill, so the button is shown here.
private struct RefreshLabel: View {
    let t: CardTheme
    let text: String
    /// Shown instead when the whole text won't fit beside the ↻ button: the reason, which
    /// is the part to act on.
    let short: String
    let color: Color
    /// A request is out: the arrow dims until it answers.
    let busy: Bool
    let help: String
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 5) {
                ViewThatFits(in: .horizontal) {
                    Text(text).lineLimit(1).fixedSize()
                    Text(short).lineLimit(1).minimumScaleFactor(0.85)
                }
                Image(systemName: "arrow.clockwise")
                    .font(.system(size: 10, weight: .semibold))
                    .frame(width: 17, height: 17)
                    .background(Circle().fill(t.chip))
                    .opacity(busy ? 0.4 : 1)
            }
            .font(.card(11))
            .foregroundStyle(hover ? t.fg : color)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .keyboardShortcut("r", modifiers: .command)
        .onHover { hover = $0 }
        .help(help)
        .accessibilityLabel("\(text). Refresh now")
    }
}

private struct HeaderButton<Icon: View>: View {
    let t: CardTheme
    let active: Bool
    let label: String
    let action: () -> Void
    @ViewBuilder let icon: (Color) -> Icon
    @State private var hover = false

    var body: some View {
        let on = hover || active
        Button(action: action) {
            icon(on ? t.fg : t.sub)
                .frame(width: 17, height: 17)
                .frame(width: 30, height: 30)
                .background(RoundedRectangle(cornerRadius: 9).fill(on ? t.chip : .clear))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .help(label)
        .accessibilityLabel(label)
    }
}

/// The four-line spark beside the title.
struct Spark: View {
    let color: Color

    var body: some View {
        Canvas { ctx, size in
            let k = size.width / 24, c = CGPoint(x: size.width / 2, y: size.height / 2)
            var p = Path()
            for deg in [0.0, 45, 90, 135] {
                let a = deg * .pi / 180, dx = 9 * k * sin(a), dy = 9 * k * cos(a)
                p.move(to: CGPoint(x: c.x - dx, y: c.y + dy))
                p.addLine(to: CGPoint(x: c.x + dx, y: c.y - dy))
            }
            ctx.stroke(p, with: .color(color), style: StrokeStyle(lineWidth: 2.6 * k, lineCap: .round))
        }
        .accessibilityHidden(true)
    }
}

/// The view toggle shows the *other* view: a ring while in bars, three lines while in rings.
private struct ViewIcon: View {
    let showsRing: Bool
    let color: Color

    var body: some View {
        Canvas { ctx, size in
            let k = size.width / 24
            if showsRing {
                let r = CGRect(x: 4 * k, y: 4 * k, width: 16 * k, height: 16 * k)
                // a full ring, with a quarter drawn again on top in the same colour
                ctx.stroke(Path(ellipseIn: r), with: .color(color), lineWidth: 2.2 * k)
                var arc = Path()
                arc.addArc(center: CGPoint(x: 12 * k, y: 12 * k), radius: 8 * k,
                           startAngle: .degrees(-90), endAngle: .degrees(0), clockwise: false)
                ctx.stroke(arc, with: .color(color), style: StrokeStyle(lineWidth: 2.2 * k, lineCap: .round))
            } else {
                var p = Path()
                for (y, x1) in [(7.0, 20.0), (12, 15), (17, 18)] {
                    p.move(to: CGPoint(x: 4 * k, y: y * k))
                    p.addLine(to: CGPoint(x: x1 * k, y: y * k))
                }
                ctx.stroke(p, with: .color(color), style: StrokeStyle(lineWidth: 2.4 * k, lineCap: .round))
            }
        }
    }
}

/// A settings gear: a ring with eight teeth and a hub.
private struct GearIcon: View {
    let color: Color

    var body: some View {
        Canvas { ctx, size in
            let c = CGPoint(x: size.width / 2, y: size.height / 2)
            for (r, w) in [(5.0, 1.7), (2.2, 1.6)] {
                ctx.stroke(Path(ellipseIn: CGRect(x: c.x - r, y: c.y - r, width: 2 * r, height: 2 * r)),
                           with: .color(color), lineWidth: w)
            }
            var teeth = Path()
            for i in 0..<8 {
                let a = Double(i) * .pi / 4, s = sin(a), co = cos(a)
                teeth.move(to: CGPoint(x: c.x + 5.6 * s, y: c.y - 5.6 * co))
                teeth.addLine(to: CGPoint(x: c.x + 7.8 * s, y: c.y - 7.8 * co))
            }
            ctx.stroke(teeth, with: .color(color), style: StrokeStyle(lineWidth: 2.2, lineCap: .round))
        }
    }
}
