import XCTest
@testable import UsageCore

/// Checks shared/fixtures/parity_cases.json, the same table rust/src/parity_tests.rs
/// checks, so the Swift port and the Rust reference can't drift apart.
final class ParityTests: XCTestCase {
    static let cases: [String: Any] = {
        let url = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appendingPathComponent("shared/fixtures/parity_cases.json")
        let data = try! Data(contentsOf: url)
        return try! JSONSerialization.jsonObject(with: data) as! [String: Any]
    }()

    func rows(_ key: String) -> [[Any]] { Self.cases[key] as! [[Any]] }

    /// A number, "inf", or nil for JSON null.
    func num(_ v: Any) -> Double? {
        if let s = v as? String, s == "inf" { return .infinity }
        return UsageAPI.number(v)
    }

    func testFormatting() {
        for r in rows("display_pct") {
            XCTAssertEqual(Fmt.displayPct(num(r[0])!), r[1] as! Int, "display_pct \(r)")
        }
        for r in rows("fmt_eta") { XCTAssertEqual(Fmt.eta(num(r[0])!), r[1] as! String, "fmt_eta \(r)") }
        for r in rows("fmt_dur") {
            XCTAssertEqual(Fmt.duration(num(r[0])!, compact: r[1] as! Bool), r[2] as! String, "fmt_dur \(r)")
        }
        for r in rows("fmt_tokens") { XCTAssertEqual(Fmt.tokens(num(r[0])!), r[1] as! String, "fmt_tokens \(r)") }
        for r in rows("fmt_age") { XCTAssertEqual(Fmt.age(num(r[0])!), r[1] as! String, "fmt_age \(r)") }
    }

    func testTimesAndKeys() {
        for r in rows("parse_iso") {
            let got = parseISO(r[0] as? String)?.timeIntervalSince1970
            if let want = num(r[1]) {
                XCTAssertNotNil(got, "parse_iso \(r)")
                XCTAssertEqual(got ?? 0, want, accuracy: 1e-5, "parse_iso \(r)")
            } else {
                XCTAssertNil(got, "parse_iso \(r)")
            }
        }
        for r in rows("reset_key") {
            XCTAssertEqual(resetKey(parseISO(r[0] as? String)), r[1] as! String, "reset_key \(r)")
        }
    }

    func testVerdictsAndFreshness() {
        for r in rows("forecast_verdict") {
            let v = forecastVerdict(pct: num(r[0])!, etaNow: num(r[1]), left: num(r[2]))
            XCTAssertEqual(v.rawValue, r[3] as! String, "forecast_verdict \(r)")
        }
        let f = Self.cases["freshness"] as! [String: Any]
        let now = num(f["now"]!)!, interval = num(f["interval"]!)!
        for r in f["cases"] as! [[Any]] {
            let got = freshness(status: FetchStatus(rawValue: r[0] as! String)!, error: r[1] as! String,
                                updated: num(r[2]).map { now - $0 }, hasRows: r[3] as! Bool,
                                interval: interval, now: now)
            XCTAssertEqual(got.state.rawValue, r[4] as! String, "freshness \(r)")
            XCTAssertEqual(got.label, r[5] as! String, "freshness \(r)")
            XCTAssertEqual(got.reason, r[6] as! String, "freshness \(r)")
        }
    }

    func testFetchPolicy() {
        for r in rows("http_status") {
            let (s, e) = UsageAPI.httpStatus(r[0] as! Int)
            XCTAssertEqual(s.rawValue, r[1] as! String)
            XCTAssertEqual(e, r[2] as! String)
        }
        var b = 0.0
        for want in Self.cases["backoff_sequence"] as! [Int] {
            b = UsageAPI.nextBackoff(b)
            XCTAssertEqual(b, Double(want))
        }
        for r in rows("offline_retry") {
            XCTAssertEqual(UsageAPI.offlineRetry(r[0] as! Int), num(r[1])!, "offline_retry \(r)")
        }
    }

    func checkWindows(_ got: [String: UsageWindow], _ want: [String: Any], file: StaticString = #filePath, line: UInt = #line) {
        for (k, any) in want {
            let w = any as! [String: Any]
            guard let g = got[k] else { return XCTFail("missing \(k)", file: file, line: line) }
            XCTAssertEqual(g.title, w["title"] as! String, file: file, line: line)
            XCTAssertEqual(g.short, w["short"] as! String, file: file, line: line)
            XCTAssertEqual(g.pct, num(w["pct"]!)!, file: file, line: line)
            if let t = num(w["resets"]!) {
                XCTAssertEqual(g.resets?.timeIntervalSince1970 ?? 0, t, accuracy: 1e-5, file: file, line: line)
            } else {
                XCTAssertNil(g.resets, file: file, line: line)
            }
        }
    }

    func testUsageResponse() {
        let u = Self.cases["usage_response"] as! [String: Any]
        let expected = u["expected"] as! [String: Any]
        let got = UsageAPI.parse(u["input"]!, showModelLimits: false)
        XCTAssertEqual(got.count, expected.count)
        checkWindows(got, expected)
        let withModels = UsageAPI.parse(u["input"]!, showModelLimits: true)
        checkWindows(withModels, expected)
        checkWindows(withModels, u["expected_with_models"] as! [String: Any])
    }

    func testAlerts() {
        let a = Self.cases["alerts"] as! [String: Any]
        let start = num(a["now"]!)!
        for c in a["cases"] as! [[Any]] {
            var state = AlertState()
            for step in c[1] as! [[String: Any]] {
                let at = start + num(step["at"]!)!
                func window(_ v: Any) -> UsageWindow {
                    let v = v as! [Any]
                    return UsageWindow(title: "", sub: "", short: "", pct: num(v[0])!,
                                       resets: num(v[1]).map { Date(timeIntervalSince1970: start + $0) })
                }
                let lim = LimitsSnapshot(windows: ["five_hour": window(step["five"]!), "seven_day": window(step["week"]!)],
                                         status: FetchStatus(rawValue: step["status"] as? String ?? "ok")!,
                                         updated: at - (num(step["age"] as Any) ?? 0))
                var m = buildModel(lim, history: History(samples: []), interval: 120, now: at)
                m.verdict = (step["verdict"] as? String).flatMap(Verdict.init(rawValue:))
                m.eta = num(step["eta"] as Any)
                let got = alertsDue(lim, model: m, settings: AppSettings(), state: &state, now: at).map(\.title)
                XCTAssertEqual(got, step["expect"] as! [String], "alerts \(c[0]) at \(step["at"]!)")
                // what's saved must be enough to carry on after a restart
                let data = try! JSONSerialization.data(withJSONObject: state.json)
                let reread = AlertState(json: try! JSONSerialization.jsonObject(with: data) as! [String: Any])
                XCTAssertEqual(reread, state, "\(c[0])")
                state = reread
            }
        }
    }

    func testEtaAndHistoryLine() {
        let e = Self.cases["eta"] as! [String: Any]
        let now = num(e["now"]!)!
        let resets = Date(timeIntervalSince1970: now + num(e["resets_in"]!)!)
        for name in ["rising", "flat"] {
            let k = e[name] as! [String: Any]
            let start = num(k["start"]!)!, perMin = num(k["per_min"]!)!
            let r = formatISO(resets)
            let h = History(samples: (0..<10).map { i in
                Sample(t: now - 540 + Double(i) * 60, w: ["five_hour": .init(pct: start + perMin * Double(i), resets: r)])
            })
            let w = UsageWindow(title: "Session", sub: "", short: "5h", pct: num(k["window_pct"]!)!, resets: resets)
            let got = h.etaSeconds("five_hour", window: w, at: now)!
            let want = num(k["expected"]!)!
            if want.isInfinite { XCTAssertTrue(got.isInfinite, name) } else { XCTAssertEqual(got, want, accuracy: 1, name) }
        }
        let s = Sample.decode(line: Data((Self.cases["history_line"] as! String).utf8))!
        XCTAssertEqual(s.w["five_hour"]?.pct, 12.5)
        XCTAssertEqual(s.w["seven_day"], Sample.Entry(pct: 3, resets: nil))
    }
}
