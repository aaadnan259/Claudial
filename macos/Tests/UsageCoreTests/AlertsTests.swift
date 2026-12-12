import XCTest
@testable import UsageCore

/// What the shared table (ParityTests.testAlerts) doesn't cover: the rules that are
/// stricter than on Windows, the wording, saved state, permission and delivery.
final class AlertsTests: XCTestCase {
    private let now: Double = 1_800_000_000
    private let utc = TimeZone(identifier: "UTC")!

    private func lim(_ five: Double, resets: Double? = 7200, week: Double = 10, updated: Double? = nil) -> LimitsSnapshot {
        func w(_ pct: Double, _ r: Double?) -> UsageWindow {
            UsageWindow(title: "", sub: "", short: "", pct: pct, resets: r.map { Date(timeIntervalSince1970: now + $0) })
        }
        return LimitsSnapshot(windows: ["five_hour": w(five, resets), "seven_day": w(week, 400_000)],
                              status: .ok, updated: updated ?? now)
    }

    private func due(_ l: LimitsSnapshot, _ state: inout AlertState, settings: AppSettings = AppSettings(),
                     at: Double? = nil) -> [AlertNotice] {
        let t = at ?? now
        let m = buildModel(l, history: History(samples: []), interval: 120, now: t)
        return alertsDue(l, model: m, settings: settings, state: &state, now: t, tz: utc)
    }

    func testOldDataNeverAlertsEvenIfTheLastFetchWasOk() {
        var s = AlertState()
        let old = lim(95, updated: now - 301) // fresh means up to 2 × 120 + 60 s
        XCTAssertEqual(due(old, &s), [])
        XCTAssertEqual(s, AlertState())
        XCTAssertEqual(due(lim(95, updated: now - 300), &s).count, 1)
    }

    func testAJumpPastBothThresholdsShowsOneAlertAndRecordsBoth() {
        var s = AlertState()
        let shown = due(lim(95), &s)
        XCTAssertEqual(shown.count, 1)
        XCTAssertTrue(shown[0].body.hasPrefix("You've crossed 90% of your 5-hour limit."))
        XCTAssertEqual(s.fired["five_hour|3000012"], ["75", "90"]) // the 75% one must not come back later
        XCTAssertEqual(due(lim(96), &s), [])
    }

    func testWording() {
        var s = AlertState()
        XCTAssertEqual(due(lim(80), &s), [AlertNotice(id: "five_hour|3000012|75", title: "Claude 5-hour limit: 80% used",
                                                      body: "You've crossed 75% of your 5-hour limit. Resets 10:00 AM.")])
        // like the card, never 100% before the limit is reached
        var close = AlertState()
        XCTAssertEqual(due(lim(99.6), &close).map(\.title), ["Claude 5-hour limit: 99% used"])
        var bare = AlertState()
        XCTAssertEqual(due(lim(80, resets: nil), &bare).first?.body, "You've crossed 75% of your 5-hour limit.")
    }

    func testSwitchesTurnAlertsOff() {
        var off = AppSettings()
        off.alertThresholds = []
        off.alertOnReset = false
        off.alertOnForecast = false
        var s = AlertState()
        XCTAssertEqual(due(lim(95, resets: 60), &s, settings: off), [])
        XCTAssertEqual(due(lim(0, resets: 18_000, updated: now + 120), &s, settings: off, at: now + 120), [])
    }

    func testOldWindowsAreForgottenButNeverACurrentOne() {
        var s = AlertState()
        XCTAssertEqual(due(lim(80, resets: nil), &s).count, 1) // no reset time: its id has no number
        for i in 1...60 { s.fired["seven_day|\(i)"] = ["75"] }
        XCTAssertEqual(due(lim(80, resets: nil), &s), [])
        XCTAssertEqual(s.fired.count, 40)
        XCTAssertNotNil(s.fired["five_hour|"])
        XCTAssertNil(s.fired["seven_day|21"]) // the oldest went first
        XCTAssertNotNil(s.fired["seven_day|22"])
        XCTAssertEqual(due(lim(80, resets: nil), &s), [])
    }

    func testSavedStateKeepsTheViewAndSurvivesJunk() throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("cuw-alerts-\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: url) }
        CardState.saveView("bars", to: url)
        var s = AlertState()
        _ = due(lim(80), &s)
        CardState.saveAlerts(s, to: url)
        XCTAssertEqual(CardState.loadView(from: url), "bars")
        CardState.saveView("rings", to: url)
        XCTAssertEqual(CardState.loadAlerts(from: url), s)
        // the shape the Windows app writes
        let o = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
        XCTAssertEqual((o["alerts"] as? [String: [Int]])?["five_hour|3000012"], [75])

        let junk = #"{"alerts":{"a":7,"b":[75,"forecast",true,null,1e300,1.5]},"last_windows":{"five_hour":3,"x":{"pct":1}}}"#
        let read = AlertState(json: try JSONSerialization.jsonObject(with: Data(junk.utf8)) as! [String: Any])
        XCTAssertEqual(read.fired, ["b": ["75", "forecast"]])
        XCTAssertTrue(read.last.isEmpty)
    }

    // MARK: permission and delivery; nothing here reaches macOS

    @MainActor private final class FakeSender: AlertSender {
        var answer: NotificationPermission
        var posted: [AlertNotice] = []
        init(_ answer: NotificationPermission) { self.answer = answer }
        func permission() async -> NotificationPermission { answer }
        func post(_ notice: AlertNotice) async { posted.append(notice) }
    }

    @MainActor func testAlertsMissedWithoutPermissionDontTurnUpLater() async {
        for blocked in [NotificationPermission.notAsked, .denied, .unavailable] {
            let sender = FakeSender(blocked)
            var s = AlertState()
            var got = await deliver(due(lim(85), &s), through: sender)
            XCTAssertEqual(got, blocked)
            XCTAssertTrue(sender.posted.isEmpty)
            sender.answer = .allowed
            got = await deliver(due(lim(85), &s), through: sender)
            XCTAssertEqual(got, .allowed)
            XCTAssertTrue(sender.posted.isEmpty)
            got = await deliver(due(lim(91), &s), through: sender)
            XCTAssertEqual(sender.posted.map(\.title), ["Claude 5-hour limit: 91% used"])
        }
    }

    func testTheSettingsRowSaysWhatToDo() {
        XCTAssertNil(NotificationRow(.allowed, blocker: nil))
        XCTAssertEqual(NotificationRow(.notAsked, blocker: nil)?.button, "Allow…")
        XCTAssertEqual(NotificationRow(.denied, blocker: nil)?.note, "Turned off in System Settings")
        XCTAssertEqual(NotificationRow(.denied, blocker: nil)?.button, "Open…")
        XCTAssertEqual(NotificationRow(.unavailable, blocker: "Move it")?.note, "Move it")
        XCTAssertNil(NotificationRow(.unavailable, blocker: nil)?.button)
    }
}
