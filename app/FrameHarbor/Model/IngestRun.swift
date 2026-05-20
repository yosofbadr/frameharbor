import Foundation
import Observation

/// One ingest started by the app, as told by the engine's event stream.
@MainActor
@Observable
final class IngestRun {
    enum State {
        case running
        case cancelling
        case finished(Report)
        case failed(EngineError)
    }

    struct Failure: Hashable, Identifiable {
        var path: String
        var error: String

        var id: String { path }
    }

    let destinations: [String]
    private(set) var state = State.running
    private(set) var jobID: String?
    private(set) var progress: IngestProgress?
    /// Exponentially smoothed, so the figure is readable at ten updates a second.
    private(set) var bytesPerSecond: Double?
    private(set) var statuses: [String: FileStatus] = [:]
    private(set) var failures: [Failure] = []
    private(set) var verifiedFiles = 0
    private(set) var existingFiles = 0

    @ObservationIgnored private var interrupt: @Sendable () -> Void = {}

    init(destinations: [String]) {
        self.destinations = destinations
    }

    var isActive: Bool {
        switch state {
        case .running, .cancelling: true
        case .finished, .failed: false
        }
    }

    var isCancelling: Bool {
        if case .cancelling = state { true } else { false }
    }

    var report: Report? {
        if case .finished(let report) = state { report } else { nil }
    }

    /// Runs the ingest and returns when it has ended, for whatever reason.
    func perform(_ request: IngestRequest, with engine: any Engine) async {
        // The machine must not idle to sleep in the middle of a card.
        let activity = ProcessInfo.processInfo.beginActivity(
            options: [.userInitiated, .idleSystemSleepDisabled], reason: "Copying a camera card")
        defer { ProcessInfo.processInfo.endActivity(activity) }
        do {
            let stream = try engine.ingest(request)
            interrupt = stream.interrupt
            if isCancelling { stream.interrupt() }
            for try await batch in stream.batches { batch.forEach(apply) }
            end(with: EngineError(
                code: EngineError.malformedOutput, message: "The ingest stopped without a report."))
        } catch {
            end(with: EngineError(error))
        }
    }

    func cancel() {
        guard case .running = state else { return }
        state = .cancelling
        interrupt()
    }

    func apply(_ event: IngestEvent) {
        switch event {
        case .started(let started):
            jobID = started.jobId
        case .progress(let update):
            progress = update
            if let latest = update.bytesPerSec {
                bytesPerSecond = bytesPerSecond.map { $0 * 0.85 + latest * 0.15 } ?? latest
            }
        case .file(let file):
            settle(file)
        case .finished(let report):
            state = .finished(report)
        }
    }

    /// A file that changes on the card after it was copied is reported twice.
    /// The later event replaces the earlier one.
    private func settle(_ file: IngestEvent.SettledFile) {
        switch statuses.updateValue(file.status, forKey: file.path) {
        case .verified: verifiedFiles -= 1
        case .existing: existingFiles -= 1
        case .failed: failures.removeAll { $0.path == file.path }
        case nil: break
        }
        switch file.status {
        case .verified: verifiedFiles += 1
        case .existing: existingFiles += 1
        case .failed: failures.append(Failure(path: file.path, error: file.error ?? "Copy failed."))
        }
    }

    /// The process exits with an error code after an incomplete ingest too. The
    /// report has the last word if there is one.
    private func end(with error: EngineError) {
        if isActive { state = .failed(error) }
    }
}
