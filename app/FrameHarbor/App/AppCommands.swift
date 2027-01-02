import SwiftUI

struct AppCommands: Commands {
    let model: AppModel
    let pulseController: PulseController
    let updateController: UpdateController
    @Environment(\.openWindow) private var openWindow
    @AppStorage(PreferenceKey.showsInspector) private var showsInspector = true
    @AppStorage(PreferenceKey.showsReportDetails) private var showsReportDetails = true
    @AppStorage(PreferenceKey.tileWidth) private var tileWidth = TileWidth.standard

    private var session: SourceSession? {
        if case .source(let path) = model.selection { model.sessions[path] } else { nil }
    }

    var body: some Commands {
        CommandGroup(after: .appInfo) {
            Button("Check for Updates…") {
                updateController.checkForUpdates()
            }
            .disabled(!updateController.canCheckForUpdates)
        }

        SidebarCommands()
        ToolbarCommands()

        CommandGroup(after: .sidebar) {
            if case .report = model.selection {
                Button(showsReportDetails ? "Hide Details" : "Show Details", systemImage: "sidebar.trailing") {
                    showsReportDetails.toggle()
                }
                .keyboardShortcut("i", modifiers: [.command, .option])
            } else {
                Button(
                    showsInspector ? "Hide Ingest Options" : "Show Ingest Options", systemImage: "sidebar.trailing"
                ) {
                    showsInspector.toggle()
                }
                .keyboardShortcut("i", modifiers: [.command, .option])
            }
            Divider()
            Button("Larger Thumbnails", systemImage: "plus.magnifyingglass") {
                tileWidth = TileWidth.scaled(tileWidth, by: 1.25)
            }
            .keyboardShortcut("+")
            Button("Smaller Thumbnails", systemImage: "minus.magnifyingglass") {
                tileWidth = TileWidth.scaled(tileWidth, by: 0.8)
            }
            .keyboardShortcut("-")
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

        CommandGroup(replacing: .help) {
            Button("Send Feedback…", systemImage: "bubble.left.and.exclamationmark.bubble.right") {
                openWindow(id: "main")
                NSApp.activate()
                pulseController.presentFeedback()
            }
        }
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
        Button("Add Folder…", systemImage: "folder.badge.plus") { Self.chooseFolder(for: model) }
            .keyboardShortcut("o")
    }

    static func chooseFolder(for model: AppModel) {
        if let folder = FolderPanel.choose(title: "Add Folder", prompt: "Add") { model.showSource(at: folder) }
    }
}
