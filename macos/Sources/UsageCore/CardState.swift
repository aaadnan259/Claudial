import Foundation

/// The card's remembered view and what has been alerted, in state.json under the same keys
/// as on Windows. Other keys in the file are kept.
public enum CardState {
    private static func object(_ url: URL) -> [String: Any] {
        guard let data = try? Data(contentsOf: url),
              let o = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { return [:] }
        return o
    }

    public static func loadView(from url: URL) -> String {
        object(url)["view"] as? String == "bars" ? "bars" : "rings"
    }

    public static func saveView(_ view: String, to url: URL) {
        save(["view": view], to: url)
    }

    public static func loadAlerts(from url: URL) -> AlertState { AlertState(json: object(url)) }

    public static func saveAlerts(_ state: AlertState, to url: URL) {
        save(state.json, to: url)
    }

    private static func save(_ values: [String: Any], to url: URL) {
        let o = object(url).merging(values) { _, new in new }
        guard let data = try? JSONSerialization.data(withJSONObject: o, options: [.prettyPrinted, .sortedKeys]) else { return }
        try? data.write(to: url, options: .atomic)
    }
}
