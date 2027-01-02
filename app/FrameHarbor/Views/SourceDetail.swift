import SwiftUI

struct SourceDetail: View {
    @Environment(AppModel.self) private var model
    @AppStorage(PreferenceKey.showsInspector) private var showsInspector = true
    @AppStorage(PreferenceKey.tileWidth) private var tileWidth = TileWidth.standard
    let session: SourceSession

    var body: some View {
        content
            .navigationTitle(session.source.name)
            .navigationSubtitle(subtitle)
            .inspector(isPresented: inspectorBinding) {
                inspector
                    // Wrapped messages must not be measured any narrower than
                    // this, or they push the window's minimum height up.
                    .frame(minWidth: 250)
                    .inspectorColumnWidth(min: 250, ideal: 280, max: 380)
            }
            .toolbar { toolbar }
    }

    /// The options and the grid controls have nothing to act on unless the grid
    /// is on screen.
    private var showsBrowser: Bool { hasContents && (session.run?.isActive ?? true) }

    private var subtitle: String {
        guard session.isMounted else { return "Ejected" }
        var parts = [session.source.camera]
        if case .loaded(let contents) = session.contents {
            parts += [contents.summary.files.counted("file"), contents.summary.bytes.fileSize]
        }
        return parts.compactMap(\.self).joined(separator: " · ")
    }

    @ViewBuilder
    private var content: some View {
        if let run = session.run, !run.isActive {
            IngestSummary(session: session, run: run)
        } else {
            switch session.contents {
            case .unread:
                unread
            case .reading:
                ProgressView("Reading \(session.source.name)…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            case .failed(let error):
                UnreadableSource(session: session, error: error)
            case .loaded(let contents):
                loaded(contents)
            }
        }
    }

    private func loaded(_ contents: CardContents) -> some View {
        MediaBrowser(
            session: session, contents: contents, tileWidth: $tileWidth,
            bottomInset: session.run == nil ? 0 : IngestProgressPanel.clearance
        )
        .overlay(alignment: .bottom) {
            if let run = session.run {
                IngestProgressPanel(source: session.source, run: run)
            }
        }
    }

    private var unread: some View {
        ContentUnavailableView {
            Label(session.source.name, systemImage: session.source.symbolName)
        } description: {
            Text("This drive does not look like a camera card. Reading all of it can take a while.")
        } actions: {
            Button("Read Drive") { session.read() }
        }
    }

    @ViewBuilder
    private var inspector: some View {
        if let run = session.run {
            RunInspector(run: run)
        } else {
            IngestOptionsForm(session: session)
        }
    }

    private var inspectorBinding: Binding<Bool> {
        Binding {
            showsInspector && showsBrowser
        } set: {
            if showsBrowser { showsInspector = $0 }
        }
    }

    private var hasContents: Bool {
        if case .loaded = session.contents { true } else { false }
    }

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        @Bindable var session = session
        if showsBrowser {
            ToolbarItem(placement: .principal) {
                Picker("Show", selection: $session.filter) {
                    Text("All").tag(MediaFilter.all)
                    Text("Photos").tag(MediaFilter.photos)
                    Text("Video").tag(MediaFilter.video)
                }
                .pickerStyle(.segmented)
                .help("Choose which files the grid shows")
            }
        }
        ToolbarItemGroup {
            Button("Rescan", systemImage: "arrow.clockwise") { session.read() }
                .disabled(session.run != nil)
                .help("Read the source again")
            if session.source.isVolume {
                Button("Eject", systemImage: "eject") { model.eject(session.source) }
                    .disabled(!model.canEject(session.source))
                    .help("Eject \(session.source.name)")
            }
        }
        if showsBrowser {
            ToolbarSpacer(.fixed)
            ToolbarItem {
                Button("Ingest Options", systemImage: "sidebar.trailing") { showsInspector.toggle() }
                    .help(showsInspector ? "Hide ingest options" : "Show ingest options")
            }
        }
    }
}

private struct UnreadableSource: View {
    @Environment(PulseController.self) private var pulseController
    let session: SourceSession
    let error: EngineError

    var body: some View {
        ContentUnavailableView {
            Label("\(session.source.name) could not be read", systemImage: "lock.trianglebadge.exclamationmark")
        } description: {
            VStack(spacing: 8) {
                Text(error.message)
                if error.code == EngineError.notReadable {
                    Text("macOS asks before an app may read a card or drive. In Privacy & Security, under Files & Folders, allow FrameHarbor to use Removable Volumes, then try again.")
                }
            }
        } actions: {
            Button("Try Again") { session.read() }
            if error.code == EngineError.notReadable, let settings = Self.privacySettings {
                Link("Open Privacy Settings", destination: settings)
            }
            AppPulseErrorReportButton(
                pulse: pulseController.pulse,
                errorContext: "Source unreadable (code: \(error.code))"
            )
        }
    }

    private static let privacySettings = URL(
        string: "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders")
}
