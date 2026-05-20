import SwiftUI

@main
struct FrameHarborApp: App {
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate
    @AppStorage(PreferenceKey.showsMenuBarExtra) private var showsMenuBarExtra = true

    var body: some Scene {
        Window("FrameHarbor", id: "main") {
            MainWindow()
                .environment(delegate.model)
                .frame(minWidth: 900, minHeight: 520)
        }
        .defaultSize(width: 1180, height: 740)
        .commands { AppCommands(model: delegate.model) }
        .handlesExternalEvents(matching: ["*"])

        Settings {
            SettingsView()
                .environment(delegate.model)
        }

        MenuBarExtra(isInserted: $showsMenuBarExtra) {
            MenuBarMenu()
                .environment(delegate.model)
        } label: {
            // With a title and a symbol, VoiceOver reads the name of the symbol.
            Image(systemName: "sdcard")
                .accessibilityLabel("FrameHarbor")
        }
    }
}
