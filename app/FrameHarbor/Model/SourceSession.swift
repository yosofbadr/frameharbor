import Foundation
import Observation

/// Everything the app knows about one source: its contents, the options chosen
/// for it, the plan those options lead to, and the ingest that is running.
@MainActor
@Observable
final class SourceSession: Identifiable {
    enum Contents {
        case unread
        case reading
        case loaded(CardContents)
        case failed(EngineError)
    }

    private(set) var source: Source
    private(set) var contents = Contents.unread
    private(set) var plan: Plan?
    private(set) var planError: EngineError?
    private(set) var isPlanning = false
    private(set) var run: IngestRun?
    /// An ingest from this source that another program started.
    var foreignJob: Job?
    var isMounted = true
    var filter = MediaFilter.all

    var options: IngestOptions {
        didSet {
            if options != oldValue { updatePlan(after: .milliseconds(350)) }
        }
    }

    var catalog: LayoutCatalog
    @ObservationIgnored var onStart: (SourceSession, IngestRun) -> Void = { _, _ in }
    @ObservationIgnored var onFinish: (SourceSession, IngestRun) -> Void = { _, _ in }
    @ObservationIgnored private let engine: any Engine
    @ObservationIgnored private var scanTask: Task<Void, Never>?
    @ObservationIgnored private var planTask: Task<Void, Never>?

    nonisolated let id: String

    init(source: Source, options: IngestOptions, catalog: LayoutCatalog, engine: any Engine) {
        id = source.path
        self.source = source
        self.options = options
        self.catalog = catalog
        self.engine = engine
    }

    /// Takes over fresh volume details without losing the camera model that
    /// the scan read from the photos.
    func update(_ source: Source) {
        var updated = source
        if case .loaded = contents { updated.camera = self.source.camera }
        if updated != self.source { self.source = updated }
        isMounted = true
    }

    // MARK: Contents

    /// Reading a whole backup drive just because it was clicked would be rude,
    /// so only cards and folders the user added are read without asking.
    var readsAutomatically: Bool { source.isCard || !source.isVolume }

    func readIfNeeded() {
        if case .unread = contents, readsAutomatically { read() }
    }

    func read() {
        guard run?.isActive != true else { return }
        scanTask?.cancel()
        contents = .reading
        scanTask = Task {
            do {
                var (source, contents) = try await Self.load(id, with: engine)
                try Task.checkCancellation()
                source.lastIngest = self.source.lastIngest
                self.source = source
                self.contents = .loaded(contents)
                updatePlan()
            } catch is CancellationError {
                return
            } catch {
                contents = .failed(EngineError(error))
            }
        }
    }

    @concurrent
    private static func load(_ path: String, with engine: any Engine) async throws -> (Source, CardContents) {
        let scan = try await engine.scan(path)
        return (scan.source, CardContents(scan: scan))
    }

    /// Lets go of the volume so that it can be ejected.
    func stopReading() {
        scanTask?.cancel()
        planTask?.cancel()
        isPlanning = false
        if case .reading = contents { contents = .unread }
    }

    // MARK: Plan

    var request: IngestRequest {
        options.request(for: source, catalog: catalog)
    }

    var planSummary: PlanSummary? {
        plan.map(PlanSummary.init)
    }

    /// The layout row shows this error, so the plan does not repeat it.
    var hasInvalidLayout: Bool { planError?.code == EngineError.invalidLayout }

    /// Why an ingest cannot start right now, or nil when it can.
    var blocker: String? {
        if foreignJob != nil { return "Another ingest from this source is running." }
        switch contents {
        case .unread, .reading: return "Reading \(source.name)…"
        case .failed: return "\(source.name) could not be read."
        case .loaded: break
        }
        if options.destinations.isEmpty { return "Choose a destination." }
        if hasInvalidLayout { return "The folder layout is not valid." }
        if let planError { return planError.message }
        guard let plan, let planSummary, !isPlanning else { return "Checking the destination…" }
        if !plan.ready { return "Resolve the \(plan.problems.count == 1 ? "problem" : "problems") above to continue." }
        if planSummary.newFiles == 0 { return "Every file is already there." }
        return nil
    }

    func updatePlan(after delay: Duration = .zero) {
        planTask?.cancel()
        guard case .loaded = contents, run == nil else { return }
        guard !options.destinations.isEmpty else {
            plan = nil
            planError = nil
            isPlanning = false
            return
        }
        isPlanning = true
        planTask = Task {
            do {
                try await Task.sleep(for: delay)
                let plan = try await engine.plan(request)
                try Task.checkCancellation()
                self.plan = plan
                planError = nil
            } catch is CancellationError {
                return
            } catch {
                plan = nil
                planError = EngineError(error)
            }
            isPlanning = false
        }
    }

    // MARK: Ingest

    func start() {
        guard run?.isActive != true, foreignJob == nil, !options.destinations.isEmpty else { return }
        planTask?.cancel()
        isPlanning = false
        let run = IngestRun(destinations: options.destinations)
        self.run = run
        onStart(self, run)
        let request = request
        Task {
            await run.perform(request, with: engine)
            onFinish(self, run)
        }
    }

    func dismissRun() {
        guard let run, !run.isActive else { return }
        let hasNewFiles = run.report?.addedFilesNote != nil
        self.run = nil
        guard isMounted else { return }
        if hasNewFiles {
            read()
        } else if case .loaded = contents {
            updatePlan()
        } else {
            readIfNeeded()
        }
    }
}
