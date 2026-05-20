import SwiftUI

struct AppCommands: Commands {
    let model: AppModel
    @AppStorage(PreferenceKey.showsInspector) private var showsInspector = true

    private var session: SourceSession? {
        if case .source(let path) = model.selection { model.sessions[path] } else { nil }
    }

    var body: some Commands {
        SidebarCommands()
        ToolbarCommands()

        CommandGroup(after: .sidebar) {
            Button(showsInspector ? "Hide Ingest Options" : "Show Ingest Options", systemImage: "sidebar.trailing") {
                showsInspector.toggle()
            }
            .keyboardShortcut("i", modifiers: [.command, .option])
        }

        CommandGroup(replacing: .newItem) {
            AddFolderButton(model: model)
        }

        CommandMenu("Source") {
            Button("Ingest", systemImage: "square.and.arrow.down") { session?.start() }
                .keyboardShortcut(.return)
                .disabled(session.map { $0.blocker != nil || $0.run != nil } ?? true)
            Button("Cancel Ingest", systemImage: "stop.circle") { cancelIngest() }
                .keyboardShortcut(".")
                .disabled(!canCancel)
            Divider()
            Button("Rescan", systemImage: "arrow.clockwise") { session?.read() }
                .keyboardShortcut("r")
                .disabled(session == nil || session?.run != nil)
            Button("Show in Finder", systemImage: "folder") {
                if let session { Finder.open(session.source.url) }
            }
            .keyboardShortcut("r", modifiers: [.command, .shift])
            .disabled(session?.isMounted != true)
            Button("Eject", systemImage: "eject") {
                if let session { model.eject(session.source) }
            }
            .keyboardShortcut("e")
            .disabled(session.map { !model.canEject($0.source) } ?? true)
        }

        // There is no help book, and an item that opens nothing is worse than none.
        CommandGroup(replacing: .help) {}
    }

    private var canCancel: Bool {
        if case .job = model.selection { return true }
        return session?.run?.isActive == true
    }

    private func cancelIngest() {
        if case .job(let id) = model.selection, let job = model.foreignJobs.first(where: { $0.jobId == id }) {
            model.cancel(job)
        } else {
            session?.run?.cancel()
        }
    }
}

struct AddFolderButton: View {
    let model: AppModel

    var body: some View {
        Button("Add Folder…", systemImage: "folder.badge.plus") {
            if let folder = FolderPanel.choose(title: "Add Folder", prompt: "Add") { model.showSource(at: folder) }
        }
        .keyboardShortcut("o")
    }
}
