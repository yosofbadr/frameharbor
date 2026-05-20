import Foundation
import Testing

@MainActor
@Suite("Ingest run")
struct IngestRunTests {
    private let request = IngestRequest(source: "/Volumes/EOS_DIGITAL", destinations: ["/tmp/a"], layout: "date")

    @Test func reducesFixtureToFinalState() async throws {
        let run = IngestRun(destinations: request.destinations)
        await run.perform(request, with: FixtureEngine())

        let report = try #require(run.report)
        #expect(report.outcome == .incomplete)
        #expect(!run.isActive)
        #expect(run.jobID == "20260513-141502-x7k2")
        #expect(run.progress?.fraction == 1)
        #expect(run.progress?.phase == .finishing)
        #expect(run.verifiedFiles == report.totals.verified)
        #expect(run.existingFiles == report.totals.existing)
        #expect(run.failures.map(\.path) == ["DCIM/100CANON/IMG_0002.JPG"])
        #expect(run.failures.first?.error == "Source file changed while it was being copied.")
        #expect(run.statuses.count == report.totals.files)
    }

    @Test func laterFileEventReplacesTheEarlierOne() {
        let run = IngestRun(destinations: [])
        run.apply(.file(.init(path: "A.JPG", status: .verified, error: nil)))
        run.apply(.file(.init(path: "B.JPG", status: .existing, error: nil)))
        run.apply(.file(.init(path: "A.JPG", status: .failed, error: "Changed.")))
        run.apply(.file(.init(path: "A.JPG", status: .failed, error: "Changed again.")))
        #expect(run.verifiedFiles == 0)
        #expect(run.existingFiles == 1)
        #expect(run.statuses == ["A.JPG": .failed, "B.JPG": .existing])
        #expect(run.failures == [.init(path: "A.JPG", error: "Changed again.")])
    }

    @Test func speedIsSmoothed() throws {
        let run = IngestRun(destinations: [])
        for event in try FixtureEngine.events("ingest.ndjson", as: IngestEvent.self).prefix(9) { run.apply(event) }
        let speed = try #require(run.bytesPerSecond)
        #expect(speed > 183_500_800 && speed < 201_326_592)
    }

    @Test func streamWithoutReportIsAFailure() async throws {
        let run = IngestRun(destinations: [])
        await run.perform(request, with: InterruptedEngine())
        guard case .failed(let error) = run.state else {
            Issue.record("Expected the run to fail")
            return
        }
        #expect(error.code == "source_busy")
    }

    @Test func cancellingRunIsStillActive() {
        let run = IngestRun(destinations: [])
        run.cancel()
        #expect(run.isCancelling)
        #expect(run.isActive)
    }
}

/// Fails the way the CLI does when it refuses to start.
private struct InterruptedEngine: Engine {
    private let fixtures = FixtureEngine()

    func ingest(_ request: IngestRequest) -> EventStream<IngestEvent> {
        let inbox = EventInbox<IngestEvent>()
        inbox.finish(throwing: EngineError(code: "source_busy", message: "Busy."))
        return EventStream(from: inbox, interrupt: {})
    }

    func version() -> EngineVersion { fixtures.version() }
    func sources() throws -> [Source] { try fixtures.sources() }
    func scan(_ path: String) throws -> Scan { try fixtures.scan(path) }
    func plan(_ request: IngestRequest) throws -> Plan { try fixtures.plan(request) }
    func jobs() throws -> [Job] { try fixtures.jobs() }
    func cancel(jobID: String) {}
    func history() throws -> [Report] { try fixtures.history() }
    func report(jobID: String) throws -> Report { try fixtures.report(jobID: jobID) }
    func verify(jobID: String) throws -> EventStream<VerifyEvent> { try fixtures.verify(jobID: jobID) }
    func configuration() throws -> Configuration { try fixtures.configuration() }
    func save(_ configuration: Configuration) {}
    func layouts() throws -> LayoutCatalog { try fixtures.layouts() }
    func checkLayout(_ template: String) throws -> LayoutCheck { try fixtures.checkLayout(template) }
}
