import AppKit
import Observation

enum SidebarItem: Hashable {
    case source(String)
    case job(String)
    case report(String)
}

extension SidebarItem: RawRepresentable {
    init?(rawValue: String) {
        let parts = rawValue.split(separator: ":", maxSplits: 1).map(String.init)
        guard parts.count == 2 else { return nil }
        switch parts[0] {
        case "source": self = .source(parts[1])
        case "job": self = .job(parts[1])
        case "report": self = .report(parts[1])
        default: return nil
        }
    }

    var rawValue: String {
        switch self {
        case .source(let path): "source:" + path
        case .job(let id): "job:" + id
        case .report(let id): "report:" + id
        }
    }
}

@MainActor
@Observable
final class AppModel {
    enum EngineState: Equatable {
        case checking
        case ready
        case missing
        case incompatible(String)
    }

    private(set) var engineState = EngineState.checking
    /// Set once `engineState` is ready.
    private(set) var engine: (any Engine)?
    private(set) var configuration = Configuration(destinations: [], layout: "date", eject: false, mhl: true)
    private(set) var catalog = LayoutCatalog.empty

    private(set) var volumes: [Source] = []
    private(set) var folders: [String]
    private(set) var sessions: [String: SourceSession] = [:]
    private(set) var history: [Report] = []
    private(set) var foreignJobs: [Job] = []
    private(set) var ejecting: Set<String> = []

    var selection: SidebarItem? {
        didSet {
            preferences.set(selection?.rawValue, forKey: PreferenceKey.selection)
            readSelection()
        }
    }

    /// A message for the user about something that is not tied to one view.
    var alert: String?

    @ObservationIgnored var onIngestStarted: (IngestRun) -> Void = { _ in }
    @ObservationIgnored var onIngestFinished: (Source, IngestRun) -> Void = { _, _ in }
    @ObservationIgnored var onReverifyUsed: () -> Void = {}
    @ObservationIgnored private let locateEngine: () -> (any Engine)?
    @ObservationIgnored private let preferences: UserDefaults
    @ObservationIgnored private var reports: [String: ReportModel] = [:]
    @ObservationIgnored private var ownJobs: Set<String> = []
    @ObservationIgnored private var saveTask: Task<Void, Never>?
    @ObservationIgnored private var observers: [Task<Void, Never>] = []
    /// Links that arrived before the volumes were known.
    @ObservationIgnored private var waitingLinks: [URL] = []

    init(preferences: UserDefaults = .standard, locateEngine: @escaping () -> (any Engine)?) {
        self.preferences = preferences
        self.locateEngine = locateEngine
        folders = preferences.stringArray(forKey: PreferenceKey.folders) ?? []
        selection = preferences.string(forKey: PreferenceKey.selection).flatMap(SidebarItem.init)
    }

    // MARK: Start

    func start() async {
        engineState = .checking
        guard let engine = locateEngine() else {
            engineState = .missing
            return
        }
        guard let version = try? await engine.version() else {
            engineState = .incompatible("The frameharbor tool inside the app did not answer.")
            return
        }
        guard version.contract == EngineVersion.supportedContract else {
            engineState = .incompatible(
                "This app needs frameharbor with contract \(EngineVersion.supportedContract). "
                    + "The one it found, version \(version.version), has contract \(version.contract).")
            return
        }
        self.engine = engine
        do {
            catalog = try await engine.layouts()
        } catch {
            engineState = .incompatible(error.localizedDescription)
            return
        }
        await refreshConfiguration()
        await refreshSources()
        engineState = .ready
        observe()
        await refreshHistory()
        await refreshJobs()
        if case .report(let id) = selection, !history.contains(where: { $0.jobId == id }) { selection = nil }
        let links = waitingLinks
        waitingLinks = []
        links.forEach(open)
        if selection == nil { selection = sources.first(where: \.isCard).map { .source($0.path) } }
        readSelection()
    }

    private func observe() {
        observers.forEach { $0.cancel() }
        let center = NSWorkspace.shared.notificationCenter
        let volumeChanges = [
            NSWorkspace.didMountNotification, NSWorkspace.didUnmountNotification,
            NSWorkspace.didRenameVolumeNotification,
        ]
        observers = volumeChanges.map { name in
            Task { [weak self] in
                for await _ in center.notifications(named: name).map({ _ in () }) {
                    await self?.refreshSources()
                }
            }
        }
        if let watcher = FolderWatcher(DataDirectory.reports()) {
            observers.append(Task { [weak self] in
                for await _ in watcher.changes { await self?.refreshHistory() }
            })
        }
    }

    // MARK: Sources

    /// Mounted volumes, then added folders, then anything that has gone away
    /// while its result is still on screen.
    var sources: [Source] {
        let listed = volumes + folders.map { sessions[$0]?.source ?? Source(folder: $0) }
        let paths = Set(listed.map(\.path))
        let retained = sessions.values.filter { !paths.contains($0.id) }.map(\.source)
        return listed + retained.sorted { $0.name < $1.name }
    }

    func refreshSources() async {
        guard let engine, let found = try? await engine.sources() else { return }
        let paths = Set(found.map(\.path))
        volumes = found
        for source in found {
            if let session = sessions[source.path], session.isMounted {
                session.update(source)
            } else if sessions[source.path]?.run?.isActive != true {
                // A different card can come back under the same name.
                makeSession(for: source)
                if source.isCard, selection == nil, engineState == .ready { selection = .source(source.path) }
            }
        }
        for session in sessions.values where session.source.isVolume && !paths.contains(session.id) {
            session.isMounted = false
            if session.run == nil { sessions[session.id] = nil }
        }
        for folder in folders where sessions[folder] == nil { makeSession(for: Source(folder: folder)) }
        if case .source(let path) = selection, sessions[path] == nil { selection = nil }
        readSelection()
    }

    private func makeSession(for source: Source) {
        guard let engine else { return }
        let session = SourceSession(
            source: source, options: defaultOptions, catalog: catalog, engine: engine)
        session.onStart = { [weak self] _, run in self?.onIngestStarted(run) }
        session.onFinish = { [weak self] session, run in self?.finish(session, run) }
        sessions[source.path] = session
    }

    private func readSelection() {
        if case .source(let path) = selection { sessions[path]?.readIfNeeded() }
    }

    func isFolder(_ source: Source) -> Bool { folders.contains(source.path) }

    /// Shows a source, adding it to the sidebar if it is not there yet.
    func showSource(at url: URL) {
        let path = url.standardizedFileURL.path(percentEncoded: false).trimmedDirectoryPath
        var isDirectory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: path, isDirectory: &isDirectory), isDirectory.boolValue else {
            alert = "There is no folder at \(path)."
            return
        }
        if !volumes.contains(where: { $0.path == path }), !folders.contains(path) {
            folders.append(path)
            preferences.set(folders, forKey: PreferenceKey.folders)
            makeSession(for: Source(folder: path))
        }
        selection = .source(path)
    }

    func removeFolder(_ path: String) {
        guard sessions[path]?.run?.isActive != true else { return }
        folders.removeAll { $0 == path }
        preferences.set(folders, forKey: PreferenceKey.folders)
        sessions[path]?.stopReading()
        sessions[path] = nil
        if selection == .source(path) { selection = nil }
    }

    func canEject(_ source: Source) -> Bool {
        guard source.isVolume, let session = sessions[source.path] else { return false }
        return session.isMounted && session.run?.isActive != true && session.foreignJob == nil
            && !ejecting.contains(source.path)
    }

    func eject(_ source: Source) {
        guard canEject(source) else { return }
        sessions[source.path]?.stopReading()
        ejecting.insert(source.path)
        Task {
            do {
                try await Self.unmount(source.url)
            } catch {
                alert = "\(source.name) could not be ejected. \(error.localizedDescription)"
            }
            ejecting.remove(source.path)
            await refreshSources()
        }
    }

    @concurrent
    private static func unmount(_ volume: URL) async throws {
        try NSWorkspace.shared.unmountAndEjectDevice(at: volume)
    }

    // MARK: Ingests

    var activeSessions: [SourceSession] {
        sessions.values.filter { $0.run?.isActive == true }.sorted { $0.source.name < $1.source.name }
    }

    /// Average progress of the ingests the app is running, for the Dock.
    var overallProgress: Double? {
        let fractions = activeSessions.map { $0.run?.progress?.fraction ?? 0 }
        return fractions.isEmpty ? nil : fractions.reduce(0, +) / Double(fractions.count)
    }

    func ingestWithDefaults(_ session: SourceSession) {
        selection = .source(session.id)
        session.dismissRun()
        session.options = defaultOptions
        session.start()
    }

    private func finish(_ session: SourceSession, _ run: IngestRun) {
        if let jobID = run.jobID { ownJobs.insert(jobID) }
        onIngestFinished(session.source, run)
        Task {
            await refreshSources()
            await refreshHistory()
        }
    }

    /// Leaves the summary of a finished ingest. If the card is gone there is
    /// nothing to return to, so the report takes its place.
    func dismissRun(of session: SourceSession) {
        let report = session.run?.report
        session.dismissRun()
        guard !session.isMounted else { return }
        sessions[session.id] = nil
        if selection == .source(session.id) { selection = report.map { .report($0.jobId) } }
    }

    func cancel(_ job: Job) {
        Task {
            do { try await engine?.cancel(jobID: job.jobId) } catch { alert = error.localizedDescription }
            await refreshJobs()
        }
    }

    // MARK: History

    func refreshHistory() async {
        guard let engine, let reports = try? await engine.history() else { return }
        history = reports
    }

    func refreshJobs() async {
        guard let engine, let jobs = try? await engine.jobs() else { return }
        let own = ownJobs.union(sessions.values.compactMap { $0.run?.jobID })
        let foreign = jobs.filter { !own.contains($0.jobId) && !startedHere($0) }
        if foreign != foreignJobs { foreignJobs = foreign }
        for session in sessions.values {
            let job = foreign.first { $0.source.path == session.id }
            if session.foreignJob?.jobId != job?.jobId { session.foreignJob = job }
        }
        // A job that was on screen when it ended turns into its report.
        if case .job(let id) = selection, !foreign.contains(where: { $0.jobId == id }) {
            selection = .report(id)
        }
    }

    /// True for a job whose first event has not reached the app yet. One source
    /// never has two ingests at once, so the path settles it.
    private func startedHere(_ job: Job) -> Bool {
        sessions[job.source.path]?.run?.isActive == true
    }

    /// Keeps the job list current while there is a window to show it in.
    func pollJobs() async {
        while !Task.isCancelled {
            if engineState == .ready, NSApp.occlusionState.contains(.visible) { await refreshJobs() }
            try? await Task.sleep(for: foreignJobs.isEmpty ? .seconds(4) : .seconds(1))
        }
    }

    func report(_ jobID: String) -> ReportModel? {
        guard let engine else { return nil }
        if let model = reports[jobID] { return model }
        reports = reports.filter { $0.value.isVerifying }
        let model = ReportModel(jobID: jobID, engine: engine)
        model.onVerify = { [weak self] in self?.onReverifyUsed() }
        reports[jobID] = model
        return model
    }

    // MARK: Defaults

    var defaultOptions: IngestOptions { IngestOptions(configuration, catalog: catalog) }

    func refreshConfiguration() async {
        guard let engine, let configuration = try? await engine.configuration() else { return }
        adopt(configuration)
    }

    var writesManifests: Bool {
        get { configuration.mhl }
        set {
            guard newValue != configuration.mhl else { return }
            var changed = configuration
            changed.mhl = newValue
            save(changed)
        }
    }

    func saveDefaults(_ options: IngestOptions) {
        guard options.differs(from: defaultOptions) else { return }
        save(configuration.adopting(options))
    }

    private func save(_ configuration: Configuration) {
        guard let engine else { return }
        adopt(configuration)
        let previousSave = saveTask
        saveTask = Task {
            await previousSave?.value
            do { try await engine.save(configuration) } catch {
                alert = "The defaults could not be saved. \(error.localizedDescription)"
                await refreshConfiguration()
            }
        }
    }

    /// Sources whose options were never touched follow the new defaults.
    private func adopt(_ configuration: Configuration) {
        let previous = defaultOptions
        self.configuration = configuration
        for session in sessions.values where session.options == previous && session.run == nil {
            session.options = defaultOptions
        }
    }

    // MARK: Links

    func open(_ url: URL) {
        guard engineState == .ready else {
            waitingLinks.append(url)
            return
        }
        if url.isFileURL {
            showSource(at: url)
            return
        }
        switch DeepLink(url) {
        case .source(let path): showSource(at: URL(filePath: path, directoryHint: .isDirectory))
        case .report(let jobID): selection = .report(jobID)
        case nil: alert = "FrameHarbor cannot open the link \(url.absoluteString)."
        }
    }
}

/// Where the engine keeps its reports. The app only watches this folder.
enum DataDirectory {
    static func reports(environment: [String: String] = ProcessInfo.processInfo.environment) -> URL {
        let home = environment["FRAMEHARBOR_HOME"].map { URL(filePath: $0, directoryHint: .isDirectory) }
            ?? .applicationSupportDirectory.appending(path: "FrameHarbor")
        return home.appending(path: "reports")
    }
}

extension String {
    fileprivate var trimmedDirectoryPath: String {
        count > 1 && hasSuffix("/") ? String(dropLast()) : self
    }
}
