import ServiceManagement
import SwiftUI

struct SettingsView: View {
    var body: some View {
        TabView {
            Tab("General", systemImage: "gearshape") { GeneralSettings() }
            Tab("Ingest", systemImage: "sdcard") { IngestSettings() }
        }
        .frame(width: 480)
        .fixedSize(horizontal: false, vertical: true)
    }
}

private struct GeneralSettings: View {
    @Environment(PulseController.self) private var pulseController
    @AppStorage(PreferenceKey.showsMenuBarExtra) private var showsMenuBarExtra = true
    @AppStorage(PreferenceKey.notifiesWhenFinished) private var notifies = true
    @State private var opensAtLogin = SMAppService.mainApp.status == .enabled
    @State private var loginProblem: String?

    var body: some View {
        Form {
            Section {
                Toggle("Show in menu bar", isOn: $showsMenuBarExtra)
                Toggle("Open at login", isOn: $opensAtLogin)
                    .onChange(of: opensAtLogin) { setOpensAtLogin() }
                if let loginProblem { ProblemLabel(message: loginProblem) }
            }
            Section {
                Toggle("Notify when an ingest finishes", isOn: $notifies)
            } footer: {
                Text("Notifications appear when you are working in another app.")
            }
            Section("Privacy") {
                AppPulseTelemetryToggle(pulse: pulseController.pulse)
            }
        }
        .formStyle(.grouped)
    }

    private func setOpensAtLogin() {
        let service = SMAppService.mainApp
        guard opensAtLogin != (service.status == .enabled) else { return }
        loginProblem = nil
        do {
            if opensAtLogin { try service.register() } else { try service.unregister() }
        } catch {
            loginProblem = error.localizedDescription
            opensAtLogin = service.status == .enabled
        }
    }
}

private struct IngestSettings: View {
    @Environment(AppModel.self) private var model
    @State private var options = IngestOptions()

    var body: some View {
        @Bindable var model = model
        Form {
            Section("Destinations") {
                DestinationList(destinations: $options.destinations)
            }
            Section("Folders") {
                LayoutPicker(layout: $options.layout)
            }
            Section {
                Toggle("Eject when verified", isOn: $options.eject)
            } footer: {
                Text("New cards start with these options. You can change them for each ingest.")
            }
            Section {
                Toggle("Write ASC MHL manifests", isOn: $model.writesManifests)
            } footer: {
                Text("Each destination gets a list of checksums that other tools can use to check the copies.")
            }
        }
        .formStyle(.grouped)
        .onAppear { options = model.defaultOptions }
        .task(id: options) { await save() }
    }

    /// Waits for a pause in typing, and never stores a template the engine
    /// would refuse.
    private func save() async {
        try? await Task.sleep(for: .milliseconds(400))
        guard !Task.isCancelled, options.differs(from: model.defaultOptions), let engine = model.engine else { return }
        if model.catalog.preset(matching: options.layout) == nil {
            guard let check = try? await engine.checkLayout(options.layout), check.valid else { return }
        }
        model.saveDefaults(options)
    }
}
