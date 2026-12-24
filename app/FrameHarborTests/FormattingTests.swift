import Foundation
import Testing

@Suite("Formatting")
struct FormattingTests {
    @Test func counts() {
        #expect(1.counted("file") == "1 file")
        #expect(0.counted("file") == "0 files")
        #expect(1284.counted("file") == "\(1284.formatted()) files")
    }

    @Test func times() {
        #expect(0.4.elapsedTime == "less than a second")
        #expect(322.0.elapsedTime.contains("5"))
        #expect(0.0.remainingTime.hasSuffix("remaining"))
        #expect(200.0.remainingTime.contains("3"))
    }

    @Test func headlinesNeverPromiseThatTheCardCanBeErased() throws {
        var report = try FixtureEngine().report(jobID: "")
        for outcome in [Outcome.verified, .incomplete, .cancelled, .failed] {
            report.outcome = outcome
            let text = [report.headline, report.detail, report.addedFilesNote ?? ""].joined().lowercased()
            #expect(!text.contains("safe") && !text.contains("erase") && !text.contains("format"))
        }
    }

    @Test func addedFilesAreMentionedOnlyWhenThereAreSome() throws {
        var report = try FixtureEngine().report(jobID: "")
        report.addedFiles = 0
        #expect(report.addedFilesNote == nil)
        report.addedFiles = 1
        #expect(report.addedFilesNote?.hasPrefix("1 file was added to EOS_DIGITAL") == true)
        report.addedFiles = 3
        #expect(report.addedFilesNote?.hasPrefix("3 files were added to EOS_DIGITAL") == true)
    }

    @Test func lastIngestSaysHowItEnded() {
        var ingest = Source.LastIngest(jobId: "a", finishedAt: .now, outcome: .verified)
        #expect(ingest.summary.hasPrefix("Copied "))
        #expect(!ingest.summary.contains(Date.now.formatted(.dateTime.year())))
        ingest.finishedAt = .distantPast
        ingest.outcome = .incomplete
        #expect(ingest.summary.hasPrefix("Partly copied "))
    }

    @Test func verifiedHeadlineCountsNewFiles() throws {
        let report = try #require(try FixtureEngine().history().last)
        #expect(report.headline == "\(1284.formatted()) files verified")
    }

    @Test func headlineWhenNothingWasNew() throws {
        var report = try #require(try FixtureEngine().history().last)
        report.totals.verified = 0
        report.totals.existing = 12
        #expect(report.headline == "12 files already there")
    }

    @Test func tilesNameWhatTheyHold() {
        func item(_ path: String, _ kind: MediaKind, pair: Bool = false) -> MediaItem {
            MediaItem(path: path, name: "", kind: kind, bytes: 0, captured: .now, files: [path], isRawPair: pair)
        }
        #expect(item("DCIM/IMG_0001.JPG", .photo, pair: true).format == "RAW + JPEG")
        #expect(item("DCIM/IMG_0001.HEIC", .photo).format == "HEIC")
        #expect(item("DCIM/IMG_0002.CR3", .raw).format == "RAW")
        #expect(item("DCIM/MVI_0003.MP4", .video).format == "Video")
        #expect(item("CLIP/C0001M01.XML", .sidecar).format == "XML")
    }

    @Test func layoutProblemReadsAsASentence() {
        var check = LayoutCheck(template: "{camera", valid: false, error: "unmatched brace in `{camera`")
        #expect(check.problem == "Unmatched brace in “{camera”.")
        check.error = nil
        #expect(check.problem == nil)
    }
}
