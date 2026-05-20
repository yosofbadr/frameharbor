import AppKit

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    let model = AppModel { CommandLineEngine.locate().map(CommandLineEngine.init) }
    private let notifier = Notifier()
    private let dockProgress = DockProgress()

    func applicationWillFinishLaunching(_ notification: Notification) {
        UserDefaults.standard.register(defaults: PreferenceKey.defaults)
        NSWindow.allowsAutomaticWindowTabbing = false
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        model.onIngestFinished = { [notifier] source, run in notifier.announce(run, from: source) }
        Task { await model.start() }
        Task { [model, dockProgress] in
            for await progress in Observations({ model.overallProgress }) { dockProgress.show(progress) }
        }
    }

    func applicationDidBecomeActive(_ notification: Notification) {
        Task { await model.refreshConfiguration() }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        !UserDefaults.standard.bool(forKey: PreferenceKey.showsMenuBarExtra) && model.activeSessions.isEmpty
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        let active = model.activeSessions
        guard !active.isEmpty else { return .terminateNow }
        let alert = NSAlert()
        alert.messageText = active.count == 1
            ? "\(active[0].source.name) is still being copied."
            : "\(active.count) ingests are still running."
        alert.informativeText = "Copying goes on after FrameHarbor quits. Open the app again to follow it."
        alert.addButton(withTitle: "Quit")
        alert.addButton(withTitle: "Cancel")
        return alert.runModal() == .alertFirstButtonReturn ? .terminateNow : .terminateCancel
    }
}
