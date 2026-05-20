import Foundation
import Testing

@Suite("Fixtures decode")
struct FixtureTests {
    private let engine = FixtureEngine()

    @Test func sources() throws {
        let sources = try engine.sources()
        #expect(sources.map(\.name) == ["EOS_DIGITAL", "Photos SSD"])
        #expect(sources[0].isCard)
        #expect(sources[1].camera == nil)
        #expect(sources[0].lastIngest?.jobId == "20260513-141502-x7k2")
        #expect(sources[0].lastIngest?.outcome == .incomplete)
        #expect(sources[1].lastIngest == nil)
    }

    @Test func scan() throws {
        let scan = try engine.scan("/Volumes/EOS_DIGITAL")
        #expect(scan.entries?.count == scan.files)
        #expect(scan.kinds.map(\.bytes).reduce(0, +) == scan.bytes)
        #expect(scan.skipped.first?.reason == "symlink")
        #expect(scan.captured != nil)
    }

    @Test func plan() throws {
        let plan: Plan = try FixtureEngine.decode("plan.json")
        #expect(!plan.ready)
        #expect(plan.problems.first?.code == "not_enough_space")
        #expect(plan.entries?.count == plan.files)
    }

    @Test func report() throws {
        let report = try engine.report(jobID: "20260513-141502-x7k2")
        #expect(report.outcome == .incomplete)
        #expect(report.files?.count == report.totals.files)
        #expect(report.finishedAt.timeIntervalSince(report.startedAt) == 8)
        #expect(report.addedFiles != nil)
        #expect(report.destinations.allSatisfy { $0.manifests.count == 1 && $0.mhlError == nil })
        let manifest = try #require(report.destinations.first?.manifests.first)
        #expect(manifest.deletingLastPathComponent().path == "/Volumes/Photos SSD/Ingest/ascmhl")
    }

    /// History keeps reports from every version of the engine.
    @Test func reportFromBeforeManifests() throws {
        var json = try #require(
            try JSONSerialization.jsonObject(with: FixtureEngine.data("report.json")) as? [String: Any])
        json["added_files"] = nil
        json["destinations"] = (json["destinations"] as? [[String: Any]])?.map {
            $0.filter { $0.key != "mhl" && $0.key != "mhl_error" }
        }
        let report = try JSONDecoder.engine.decode(Report.self, from: JSONSerialization.data(withJSONObject: json))
        #expect(report.addedFiles == nil)
        #expect(report.addedFilesNote == nil)
        #expect(report.destinations.allSatisfy { $0.manifests.isEmpty })
    }

    @Test func history() throws {
        let reports = try engine.history()
        #expect(reports.map(\.outcome) == [.incomplete, .verified])
        #expect(reports.allSatisfy { $0.files == nil })
        #expect(reports[1].name == "Lisbon")
    }

    @Test func jobs() throws {
        let job = try #require(try engine.jobs().first)
        #expect(job.progress?.phase == .copying)
        #expect(job.progress?.fraction == 0.31)
    }

    @Test func configurationAndLayouts() throws {
        #expect(try engine.configuration().destinations.count == 2)
        #expect(try engine.configuration().mhl)
        let catalog = try engine.layouts()
        #expect(catalog.layouts.map(\.id) == ["date", "date-camera", "year-date-kind", "name-date", "mirror"])
        #expect(catalog.tokens.contains { $0.token == "{camera}" })
    }

    @Test func error() throws {
        let envelope: EngineError.Envelope = try FixtureEngine.decode("error.json")
        #expect(envelope.error.code == "not_ready")
        #expect(envelope.error.problems?.count == 1)
    }

    @Test func eventStreams() throws {
        let ingest: [IngestEvent] = try FixtureEngine.events("ingest.ndjson")
        let verify: [VerifyEvent] = try FixtureEngine.events("verify.ndjson")
        #expect(ingest.count == 12)
        #expect(verify.count == 3)
    }
}
