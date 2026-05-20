import Foundation
import Testing

@Suite("Card contents")
struct CardContentsTests {
    private func entry(_ path: String, _ kind: MediaKind, at seconds: Double = 0) -> Scan.Entry {
        Scan.Entry(path: path, bytes: 10, kind: kind, captured: Date(timeIntervalSince1970: 1_800_000_000 + seconds))
    }

    @Test func pairsRawWithItsPhoto() throws {
        let items = CardContents.pair([
            entry("DCIM/100CANON/IMG_0001.CR3", .raw), entry("DCIM/100CANON/IMG_0001.JPG", .photo),
        ])
        let item = try #require(items.first)
        #expect(items.count == 1)
        #expect(item.isRawPair)
        #expect(item.path == "DCIM/100CANON/IMG_0001.JPG")
        #expect(item.name == "IMG_0001")
        #expect(Set(item.files).count == 2)
    }

    @Test func sameStemInAnotherFolderIsNotAPair() {
        let items = CardContents.pair([
            entry("DCIM/100CANON/IMG_0001.CR3", .raw), entry("DCIM/101CANON/IMG_0001.JPG", .photo),
        ])
        #expect(items.count == 2)
        #expect(items.allSatisfy { !$0.isRawPair })
    }

    @Test func clipKeepsItsOwnCellNextToAPair() {
        let items = CardContents.pair([
            entry("A/1.CR3", .raw), entry("A/1.JPG", .photo), entry("A/1.MP4", .video),
        ])
        #expect(items.map(\.isRawPair).filter(\.self).count == 1)
        #expect(items.contains { $0.kind == .video && $0.files == ["A/1.MP4"] })
    }

    @Test func groupsFixtureByDay() throws {
        let contents = CardContents(scan: try FixtureEngine().scan(""))
        #expect(contents.days.map(\.items.count) == [2, 1])
        #expect(contents.hiddenFiles == 1)
        #expect(contents.summary.entries == nil)
        #expect(contents.days(matching: .video).map(\.items.count) == [1])
        #expect(contents.days(matching: .photos).map(\.items.count) == [2])
    }

    @Test func pairStatusWaitsForBothFilesAndReportsTheWorst() throws {
        let item = try #require(CardContents.pair([entry("A/1.CR3", .raw), entry("A/1.JPG", .photo)]).first)
        #expect(item.status(in: [:]) == nil)
        #expect(item.status(in: ["A/1.CR3": .verified]) == nil)
        #expect(item.status(in: ["A/1.CR3": .failed]) == .failed)
        #expect(item.status(in: ["A/1.CR3": .verified, "A/1.JPG": .existing]) == .verified)
        #expect(item.status(in: ["A/1.CR3": .existing, "A/1.JPG": .existing]) == .existing)
    }
}
