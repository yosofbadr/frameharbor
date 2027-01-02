import Foundation
import Observation

/// One copy of one file, as a row in the report table.
struct ReportRow: Identifiable, Hashable, Sendable {
    enum Status: Int, Hashable, Sendable, Comparable {
        case failed, missing, mismatched, unreachable, verified, existing

        var isProblem: Bool { self != .verified && self != .existing }

        static func < (left: Self, right: Self) -> Bool { left.rawValue < right.rawValue }
    }

    var id: Int
    var name: String
    var kind: MediaKind
    var bytes: Int64
    var status: Status
    var error: String?
    var destination: String
    var relativePath: String

    var path: String { destination + "/" + relativePath }
    var kindName: String { kind.name }
}

struct ReportQuery: Hashable, Sendable {
    var onlyProblems = false
    var search = ""
    var order = [KeyPathComparator(\ReportRow.name, comparator: .localizedStandard)]

    func apply(to rows: [ReportRow]) -> [ReportRow] {
        rows.filter { row in
            (!onlyProblems || row.status.isProblem)
                && (search.isEmpty || row.relativePath.localizedStandardContains(search))
        }
        .sorted(using: order)
    }
}

/// A past ingest and, when asked for, a fresh check of what it wrote.
@MainActor
@Observable
final class ReportModel {
    enum State {
        case loading
        case loaded(Report)
        case failed(EngineError)
    }

    enum Verification {
        case running(VerifyEvent.Progress?)
        case finished(VerifyEvent.Result)
        case failed(EngineError)
    }

    let jobID: String
    private(set) var state = State.loading
    private(set) var verification: Verification?
    private(set) var rows: [ReportRow] = []
    private(set) var visibleRows: [ReportRow] = []
    var query = ReportQuery()

    @ObservationIgnored var onVerify: () -> Void = {}
    @ObservationIgnored private let engine: any Engine
    @ObservationIgnored private var interrupt: @Sendable () -> Void = {}
    @ObservationIgnored private var verifyTask: Task<Void, Never>?

    init(jobID: String, engine: any Engine) {
        self.jobID = jobID
        self.engine = engine
    }

    var isVerifying: Bool {
        if case .running = verification { true } else { false }
    }

    func load() async {
        guard rows.isEmpty else { return }
        do {
            let (report, rows) = try await Self.load(jobID, with: engine)
            self.rows = rows
            state = .loaded(report)
            await arrange()
        } catch is CancellationError {
            return
        } catch {
            state = .failed(EngineError(error))
        }
    }

    @concurrent
    private static func load(_ jobID: String, with engine: any Engine) async throws -> (Report, [ReportRow]) {
        var report = try await engine.report(jobID: jobID)
        let rows = report.rows()
        report.files = nil
        return (report, rows)
    }

    /// Filters and sorts away from the main thread, then shows the result
    /// unless the query has moved on in the meantime.
    func arrange() async {
        let query = query
        let arranged = await Self.arrange(rows, by: query)
        if query == self.query { visibleRows = arranged }
    }

    @concurrent
    private static func arrange(_ rows: [ReportRow], by query: ReportQuery) async -> [ReportRow] {
        query.apply(to: rows)
    }

    func verify() {
        guard !isVerifying else { return }
        onVerify()
        verification = .running(nil)
        verifyTask = Task {
            do {
                let stream = try engine.verify(jobID: jobID)
                interrupt = stream.interrupt
                for try await batch in stream.batches { batch.forEach(apply) }
                try Task.checkCancellation()
                endVerification(with: EngineError(
                    code: EngineError.malformedOutput, message: "The check stopped without a result."))
            } catch is CancellationError {
                return
            } catch {
                endVerification(with: EngineError(error))
            }
            await arrange()
        }
    }

    func cancelVerification() {
        guard isVerifying else { return }
        verification = nil
        interrupt()
        verifyTask?.cancel()
    }

    func apply(_ event: VerifyEvent) {
        guard isVerifying else { return }
        switch event {
        case .started: break
        case .progress(let progress): verification = .running(progress)
        case .finished(let result):
            rows = rows.marking(result)
            query.onlyProblems = rows.contains { $0.status.isProblem }
            verification = .finished(result)
        }
    }

    /// `verify` exits with an error code when it finds problems, after it has
    /// reported them. Only a check that never got that far has failed.
    private func endVerification(with error: EngineError) {
        if isVerifying { verification = .failed(error) }
    }
}

extension Report {
    func rows() -> [ReportRow] {
        var rows: [ReportRow] = []
        for file in files ?? [] {
            for copy in file.copies {
                rows.append(ReportRow(
                    id: rows.count, name: (copy.to as NSString).lastPathComponent, kind: file.kind,
                    bytes: file.bytes, status: ReportRow.Status(copy.status), error: copy.error,
                    destination: destinations[copy.destination].path, relativePath: copy.to))
            }
        }
        return rows
    }
}

extension ReportRow.Status {
    init(_ status: FileStatus) {
        switch status {
        case .verified: self = .verified
        case .existing: self = .existing
        case .failed: self = .failed
        }
    }
}

extension [ReportRow] {
    /// Shows what a later check found, on the rows it is about.
    func marking(_ result: VerifyEvent.Result) -> [ReportRow] {
        let missing = Set(result.missing)
        let mismatched = Set(result.mismatched)
        let unreachable = Set(result.unreachable)
        return map { row in
            let location = VerifyEvent.Location(destination: row.destination, path: row.relativePath)
            var row = row
            if missing.contains(location) {
                row.status = .missing
            } else if mismatched.contains(location) {
                row.status = .mismatched
            } else if unreachable.contains(row.destination) {
                row.status = .unreachable
            } else if row.status == .missing || row.status == .mismatched || row.status == .unreachable {
                row.status = .verified
            }
            return row
        }
    }
}
