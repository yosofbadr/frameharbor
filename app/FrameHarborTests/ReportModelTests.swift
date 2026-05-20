import Foundation
import Testing

@MainActor
@Suite("Report")
struct ReportModelTests {
    private func rows() throws -> [ReportRow] {
        try FixtureEngine().report(jobID: "").rows()
    }

    @Test func oneRowPerCopy() throws {
        let rows = try rows()
        #expect(rows.count == 6)
        #expect(rows[0].path == "/Volumes/Photos SSD/Ingest/2026-05-10/Canon EOS R5/IMG_0001.CR3")
        #expect(rows.filter { $0.status == .failed }.map(\.name) == ["IMG_0002.JPG"])
    }

    @Test func queryFiltersAndSorts() throws {
        let rows = try rows()
        #expect(ReportQuery(onlyProblems: true).apply(to: rows).map(\.name) == ["IMG_0002.JPG"])
        #expect(ReportQuery(search: "mvi").apply(to: rows).count == 1)
        let bySize = ReportQuery(order: [KeyPathComparator(\.bytes, order: .reverse)]).apply(to: rows)
        #expect(bySize.first?.name == "MVI_0003.MP4")
    }

    @Test func verificationMarksWhatIsMissing() throws {
        let events: [VerifyEvent] = try FixtureEngine.events("verify.ndjson")
        guard case .finished(let result) = events.last else {
            Issue.record("Expected a result")
            return
        }
        let marked = try rows().marking(result)
        #expect(marked.filter { $0.status == .missing }.map(\.name) == ["IMG_0001.XMP"])
        #expect(!result.isClean)
        #expect(result.headline == "3 of 4 copies match")
        #expect(result.detail == "1 missing")
    }

    @Test func verifyEndsWithAResult() async throws {
        let model = ReportModel(jobID: "20260513-141502-x7k2", engine: FixtureEngine())
        await model.load()
        model.verify()
        while model.isVerifying { await Task.yield() }
        guard case .finished(let result) = model.verification else {
            Issue.record("Expected a finished verification")
            return
        }
        #expect(result.checked == 4)
        #expect(model.query.onlyProblems)
    }
}
