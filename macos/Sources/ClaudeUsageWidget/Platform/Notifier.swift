import AppKit
import UserNotifications
import UsageCore

/// Alerts through macOS's notification centre. Create it only in a real .app bundle
/// (`LoginItem.blocker == nil`): elsewhere, as with `swift run`, the system call crashes.
/// Create it while the app launches: macOS wants the delegate set by the end of that.
@MainActor
final class Notifier: NSObject, AlertSender, UNUserNotificationCenterDelegate {
    private let center = UNUserNotificationCenter.current()

    override init() {
        super.init()
        center.delegate = self
    }

    func permission() async -> NotificationPermission {
        await withCheckedContinuation { done in
            center.getNotificationSettings { s in
                switch s.authorizationStatus {
                case .authorized, .provisional: done.resume(returning: .allowed)
                case .notDetermined: done.resume(returning: .notAsked)
                default: done.resume(returning: .denied)
                }
            }
        }
    }

    /// Shows macOS's own question, the first time only.
    func request() async -> NotificationPermission {
        let problem: String? = await withCheckedContinuation { done in
            center.requestAuthorization(options: [.alert, .sound]) { _, error in
                done.resume(returning: error?.localizedDescription)
            }
        }
        if let problem { Log.warn("notifications: \(problem)") }
        let now = await permission()
        Log.info("notifications asked for (macOS says: \(now))")
        return now
    }

    func post(_ notice: AlertNotice) async {
        let content = UNMutableNotificationContent()
        content.title = notice.title
        content.body = notice.body
        content.sound = .default
        let request = UNNotificationRequest(identifier: notice.id, content: content, trigger: nil)
        let problem: String? = await withCheckedContinuation { done in
            center.add(request) { error in done.resume(returning: error?.localizedDescription) }
        }
        if let problem { Log.warn("alert not shown: \(notice.title): \(problem)") } else { Log.info("alert: \(notice.title)") }
    }

    /// Without this, macOS shows no banner while the card is open.
    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification,
                                            withCompletionHandler done: @escaping (UNNotificationPresentationOptions) -> Void) {
        done([.banner, .list, .sound])
    }

    static func openSystemSettings() {
        let page = "x-apple.systempreferences:com.apple.Notifications-Settings.extension"
        let id = Bundle.main.bundleIdentifier ?? ""
        if let url = URL(string: "\(page)?id=\(id)"), NSWorkspace.shared.open(url) { return }
        // This app's own entry didn't open: the general Notifications page still does.
        Log.warn("notifications: couldn't open this app's page in System Settings; opening the list")
        if let url = URL(string: page) { NSWorkspace.shared.open(url) }
    }
}
