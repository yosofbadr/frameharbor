import SwiftUI

@main
struct FrameHarborApp: App {
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate
    @AppStorage(PreferenceKey.showsMenuBarExtra) private var showsMenuBarExtra = true

    var body: some Scene {
        Window("FrameHarbor", id: "main") {
            MainWindow()
                .environment(delegate.model)
                .environment(delegate.pulseController)
                .frame(minWidth: 900, minHeight: 520)
        }
        .defaultSize(width: 1240, height: 800)
        .commands {
            AppCommands(
                model: delegate.model,
                pulseController: delegate.pulseController,
                updateController: delegate.updateController
            )
        }
        .handlesExternalEvents(matching: ["*"])

        Settings {
            SettingsView()
                .environment(delegate.model)
                .environment(delegate.pulseController)
        }

        MenuBarExtra(isInserted: $showsMenuBarExtra) {
            MenuBarMenu()
                .environment(delegate.model)
                .environment(delegate.pulseController)
        } label: {
            // With a title and a symbol, VoiceOver reads the name of the symbol.
            Image(systemName: "sdcard")
                .accessibilityLabel("FrameHarbor")
        }
    }
}
