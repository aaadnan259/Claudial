import Foundation

// Limit alerts: thresholds (once per window), timely reset notices and "limit ahead" pace
// alerts. The same rules as rust/src/alerts.rs and linux/src/alerts.rs: stale data never
// alerts, even while the last fetch counts as ok, and percentages are rounded as on the card.

/// One notification to show. `id` is the same for the same alert of the same window.
public struct AlertNotice: Equatable, Sendable {
    public var id: String
    public var title: String
    public var body: String
}

/// What has been alerted already, kept in state.json under the same keys as on Windows
/// (`alerts` and `last_windows`), so a restart doesn't repeat anything.
public struct AlertState: Equatable, Sendable {
    public struct Seen: Equatable, Sendable {
        public var window: String
        public var pct: Double
        public var resets: String?
    }

    static let maxWindows = 40
    /// Window id ("five_hour|2992842") → what fired in it: "75", "90", "forecast".
    public var fired: [String: Set<String>] = [:]
    /// Limit key ("five_hour") → its window when last checked.
    public var last: [String: Seen] = [:]

    public init() {}

    public init(json: [String: Any]) {
        for (window, v) in json["alerts"] as? [String: Any] ?? [:] {
            let marks = (v as? [Any] ?? []).compactMap(Self.mark)
            if !marks.isEmpty { fired[window] = Set(marks) }
        }
        for (key, v) in json["last_windows"] as? [String: Any] ?? [:] {
            guard let o = v as? [String: Any], let window = o["rkey"] as? String else { continue }
            last[key] = Seen(window: window, pct: UsageAPI.number(o["pct"]) ?? 0, resets: o["resets"] as? String)
        }
    }

    /// Thresholds are numbers in the file, "forecast" is text.
    private static func mark(_ v: Any) -> String? {
        if let s = v as? String { return s }
        return UsageAPI.number(v).flatMap { Int(exactly: $0) }.map { String($0) }
    }

    public var json: [String: Any] {
        var alerts: [String: Any] = [:], windows: [String: Any] = [:]
        for (window, marks) in fired {
            alerts[window] = marks.sorted().map { (m: String) -> Any in
                if let n = Int(m) { return n }
                return m
            }
        }
        for (key, seen) in last {
            var o: [String: Any] = ["rkey": seen.window, "pct": seen.pct, "resets": NSNull()]
            if let r = seen.resets { o["resets"] = r }
            windows[key] = o
        }
        return ["alerts": alerts, "last_windows": windows]
    }

    /// Records `mark` for `window`; false if it was there already.
    fileprivate mutating func fire(_ mark: String, in window: String) -> Bool {
        fired[window, default: []].insert(mark).inserted
    }

    /// Forgets the oldest windows, never a current one: those would alert again.
    fileprivate mutating func prune(keeping current: Set<String>) {
        func bucket(_ window: String) -> Int64 { Int64(window.split(separator: "|", omittingEmptySubsequences: false).last ?? "") ?? .min }
        let old = fired.keys.filter { !current.contains($0) }.sorted { (bucket($0), $0) < (bucket($1), $1) }
        for window in old.prefix(max(fired.count - Self.maxWindows, 0)) { fired[window] = nil }
    }
}

/// How far a reset may be ahead of this Mac's clock and still count as passed: the server's
/// clock and ours can differ by a few seconds when a window rolls over.
let resetSlack: Double = 60

/// The alerts that are due now. Records them in `state` whether or not they can be shown,
/// so allowing notifications later doesn't bring up old ones.
public func alertsDue(_ lim: LimitsSnapshot, model: UsageModel, settings: AppSettings,
                      state: inout AlertState, now: Double, tz: TimeZone = .current) -> [AlertNotice] {
    guard lim.status == .ok, model.fresh.state == .fresh else { return [] }
    var out: [AlertNotice] = []
    var current = Set<String>()
    for (key, name) in [("five_hour", "5-hour limit"), ("seven_day", "Weekly limit")] {
        guard let w = lim.windows[key] else { continue }
        let window = "\(key)|\(resetKey(w.resets))"
        current.insert(window)

        let prev = state.last[key]
        if let prev, prev.window != window, settings.alertOnReset, prev.pct >= 1,
           let reset = parseISO(prev.resets)?.timeIntervalSince1970,
           (now - 1800...now + resetSlack).contains(reset) { // not one that passed long ago (asleep, not running)
            out.append(AlertNotice(id: "\(window)|reset", title: "Claude \(name) reset",
                                   body: "You're back to \(Fmt.displayPct(w.pct))%."))
        }
        if prev?.window != window || abs((prev?.pct ?? 0) - w.pct) >= 0.5 {
            state.last[key] = .init(window: window, pct: w.pct, resets: w.resets.map(formatISO))
        }

        // A jump past several thresholds at once records them all but shows only the highest:
        // the banners would only differ by a number.
        var crossed: AlertNotice?
        for th in settings.alertThresholds.sorted() {
            guard w.pct >= Double(th), state.fire(String(th), in: window) else { continue }
            let when = w.resets.map { " Resets \(Fmt.dayTime($0, now: Date(timeIntervalSince1970: now), tz: tz))." } ?? ""
            crossed = AlertNotice(id: "\(window)|\(th)", title: "Claude \(name): \(Fmt.displayPct(w.pct))% used",
                                  body: "You've crossed \(th)% of your \(name.lowercased()).\(when)")
        }
        if let crossed { out.append(crossed) }

        if key == "five_hour", settings.alertOnForecast, model.verdict == .hit,
           let eta = model.eta, eta < 1800, w.pct < 90, state.fire("forecast", in: window) {
            out.append(AlertNotice(id: "\(window)|forecast", title: "Claude: limit ahead",
                                   body: "At this pace you'll hit the 5-hour limit in \(Fmt.eta(eta))."))
        }
    }
    state.prune(keeping: current)
    return out
}

// MARK: - permission and delivery, without UserNotifications so they can be tested

/// Whether macOS lets the app show notifications.
public enum NotificationPermission: Sendable {
    case notAsked, allowed, denied
    /// This copy of the app can't use them (see `loginItemBlocker`).
    case unavailable
}

/// The Settings row shown above the alert switches until notifications are allowed.
public struct NotificationRow: Equatable, Sendable {
    public var note: String
    public var button: String?

    public init?(_ permission: NotificationPermission, blocker: String?) {
        switch permission {
        case .allowed: return nil
        case .notAsked:
            note = "Needed for the alerts below"
            button = "Allow…"
        case .denied:
            note = "Turned off in System Settings"
            button = "Open…"
        case .unavailable:
            note = blocker ?? "Not available in this copy"
            button = nil
        }
    }
}

@MainActor
public protocol AlertSender: AnyObject {
    func permission() async -> NotificationPermission
    func post(_ notice: AlertNotice) async
}

/// Posts the notices if macOS allows it, asking for the permission as it is right now.
@MainActor
public func deliver(_ notices: [AlertNotice], through sender: AlertSender) async -> NotificationPermission {
    let permission = await sender.permission()
    if permission == .allowed {
        for n in notices { await sender.post(n) }
    }
    return permission
}
