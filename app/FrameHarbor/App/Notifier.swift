import AppKit
import UserNotifications

/// Tells the user about a finished ingest when they are busy in another app.
@MainActor
final class Notifier: NSObject {
    private let center = UNUserNotificationCenter.current()
    private nonisolated static let linkKey = "link"

    override init() {
        super.init()
        center.delegate = self
    }

    func announce(_ run: IngestRun, from source: Source) {
        guard UserDefaults.standard.bool(forKey: PreferenceKey.notifiesWhenFinished), !NSApp.isActive else { return }
        let content = UNMutableNotificationContent()
        content.title = source.name
        content.sound = .default
        switch run.state {
        case .finished(let report):
            guard report.outcome != .cancelled else { return }
            content.subtitle = report.headline
            content.body = [report.detail, report.addedFilesNote].compactMap(\.self).joined(separator: " ")
            content.userInfo = [Self.linkKey: DeepLink.report(jobID: report.jobId).url.absoluteString]
        case .failed(let error):
            guard error.code != EngineError.cancelled else { return }
            content.subtitle = "Ingest failed"
            content.body = error.message
        case .running, .cancelling:
            return
        }
        Task {
            guard (try? await center.requestAuthorization(options: [.alert, .sound])) == true else { return }
            try? await center.add(UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil))
        }
    }
}

extension Notifier: UNUserNotificationCenterDelegate {
    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse
    ) async {
        guard let link = response.notification.request.content.userInfo[Self.linkKey] as? String,
            let url = URL(string: link)
        else { return }
        // Going through the URL scheme also reopens the window if it was closed.
        _ = try? await NSWorkspace.shared.open(
            [url], withApplicationAt: Bundle.main.bundleURL, configuration: NSWorkspace.OpenConfiguration())
    }
}
