import SwiftUI

struct MenuBarMenu: View {
    @Environment(AppModel.self) private var model
    @Environment(PulseController.self) private var pulseController
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        if !model.activeSessions.isEmpty || !model.foreignJobs.isEmpty {
            Section("Copying") {
                ForEach(model.activeSessions) { session in
                    Menu(Self.progress(of: session.source, session.run?.progress)) {
                        Button("Show Progress") { show(.source(session.id)) }
                        Button("Cancel Ingest") { session.run?.cancel() }
                    }
                }
                ForEach(model.foreignJobs) { job in
                    Menu(Self.progress(of: job.source, job.progress)) {
                        Button("Show Progress") { show(.job(job.jobId)) }
                        Button("Cancel Ingest") { model.cancel(job) }
                    }
                }
            }
        }
        Section("Cards") {
            ForEach(idleCards) { session in
                Menu(session.source.name) {
                    Button("Ingest with Defaults") {
                        model.ingestWithDefaults(session)
                    }
                    .disabled(model.configuration.destinations.isEmpty)
                    Button("Show Contents") { show(.source(session.id)) }
                    Divider()
                    Button("Eject") { model.eject(session.source) }
                        .disabled(!model.canEject(session.source))
                }
            }
            if idleCards.isEmpty { Text("No card inserted") }
        }
        Divider()
        Button("Open FrameHarbor") { show(nil) }
        SettingsLink { Text("Settings…") }
        Button("Send Feedback…") {
            show(nil)
            pulseController.presentFeedback()
        }
        Divider()
        Button("Quit FrameHarbor") { NSApp.terminate(nil) }
    }

    private var idleCards: [SourceSession] {
        model.volumes.filter(\.isCard).compactMap { model.sessions[$0.path] }
            .filter { $0.run?.isActive != true && $0.foreignJob == nil }
    }

    private func show(_ item: SidebarItem?) {
        if let item { model.selection = item }
        openWindow(id: "main")
        NSApp.activate()
    }

    private static func progress(of source: Source, _ progress: IngestProgress?) -> String {
        guard let progress else { return source.name }
        let percent = progress.fraction.formatted(.percent.precision(.fractionLength(0)))
        return [source.name, percent, progress.etaSecs?.remainingTime].compactMap(\.self).joined(separator: ", ")
    }
}
