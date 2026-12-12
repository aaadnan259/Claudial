import Foundation

// Launch at login, and the compact-card rule: the parts that can be tested without macOS
// registering anything.

/// What macOS says about the app as a login item.
public enum LoginItemState: String, Sendable {
    case off, on
    /// Registered, but the person has to allow it in System Settings → Login Items.
    case needsApproval
    /// macOS can't register this copy of the app (see `loginItemBlocker`).
    case unavailable
}

/// Why this copy of the app mustn't be registered, in words for the person, or nil.
/// A translocated copy runs from a temporary folder that macOS would remember instead of
/// the real app.
public func loginItemBlocker(bundlePath: String) -> String? {
    if bundlePath.contains("/AppTranslocation/") {
        return "Move the app to Applications with Finder, then reopen it"
    }
    if !bundlePath.hasSuffix(".app") { return "Only the installed app can do this" }
    return nil
}

/// The line under the Settings row.
public func loginItemNote(_ state: LoginItemState, blocker: String?) -> String? {
    if let blocker { return blocker }
    switch state {
    case .needsApproval: return "Allow it in System Settings → Login Items"
    case .unavailable: return "macOS can't add this app"
    case .off, .on: return nil
    }
}

/// The card leaves out the activity section when the whole card wouldn't fit on screen.
public enum CompactCard {
    public static let minHeight: Double = 747

    /// `override` is the CUW_SCREEN_HEIGHT test switch: it stands in for the screen's height.
    public static func isCompact(screenHeight: Double?, override: String?) -> Bool {
        guard let h = height(screenHeight, override) else { return false }
        return h < minHeight
    }

    /// The most the Settings rows may take on a small screen, so the buttons under them stay
    /// in reach; nil when there's room for everything. `settingsChrome` is the rest of the card.
    public static func settingsRowsHeight(screenHeight: Double?, override: String?) -> Double? {
        guard let h = height(screenHeight, override), h < minHeight else { return nil }
        return max(h - settingsChrome, 160)
    }

    static let settingsChrome: Double = 175

    private static func height(_ screenHeight: Double?, _ override: String?) -> Double? {
        if let override, let h = Double(override), h > 0 { return h }
        return screenHeight
    }
}
