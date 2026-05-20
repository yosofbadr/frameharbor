import Foundation
import Testing

@Suite("Event stream")
struct EventStreamTests {
    @Test(arguments: [1, 2, 7, 64, 1000, 100_000])
    func linesSurviveAnySplit(chunkSize: Int) throws {
        let data = try FixtureEngine.data("ingest.ndjson")
        var buffer = LineBuffer()
        var lines: [Data] = []
        for start in stride(from: 0, to: data.count, by: chunkSize) {
            lines += buffer.append(data.subdata(in: start..<min(start + chunkSize, data.count)))
        }
        if let last = buffer.finish() { lines.append(last) }
        #expect(lines == data.split(separator: UInt8(ascii: "\n")).map { Data($0) })
    }

    @Test func partialLineIsHeldBack() {
        var buffer = LineBuffer()
        #expect(buffer.append(Data("one\ntw".utf8)) == [Data("one".utf8)])
        #expect(buffer.append(Data("o".utf8)).isEmpty)
        #expect(buffer.append(Data("\n\n".utf8)) == [Data("two".utf8)])
        #expect(buffer.finish() == nil)
    }

    @Test func lastLineMayLackItsNewline() {
        var buffer = LineBuffer()
        #expect(buffer.append(Data("tail".utf8)).isEmpty)
        #expect(buffer.finish() == Data("tail".utf8))
        #expect(buffer.finish() == nil)
    }

    @Test func errorLineBecomesFailure() {
        let line = Data(#"{"error":{"code":"source_busy","message":"Busy."}}"#.utf8)
        let result = EventDecoder<IngestEvent>().decode(line)
        #expect(throws: EngineError(code: "source_busy", message: "Busy.")) { try result.get() }
    }

    @Test func unreadableLineBecomesFailure() {
        let result = EventDecoder<IngestEvent>().decode(Data("not json".utf8))
        guard case .failure(let error) = result else {
            Issue.record("Expected a failure")
            return
        }
        #expect(error.code == EngineError.malformedOutput)
    }

    @Test func eventsArriveTogetherAndInOrder() async throws {
        let inbox = EventInbox<Int>()
        for number in 0..<5000 { inbox.add([number]) }
        var batches: [[Int]] = []
        Task.detached {
            try? await Task.sleep(for: .milliseconds(20))
            for number in 5000..<10_000 { inbox.add([number]) }
            inbox.finish()
        }
        for try await batch in EventStream(from: inbox, interrupt: {}).batches { batches.append(batch) }
        #expect(batches.flatMap(\.self) == Array(0..<10_000))
        #expect(batches.count == 2)
    }

    @Test func eventsBeforeAnErrorAreDelivered() async {
        let inbox = EventInbox<Int>()
        inbox.add([1, 2])
        inbox.finish(throwing: EngineError(code: "source_busy", message: "Busy."))
        var received: [Int] = []
        await #expect(throws: EngineError(code: "source_busy", message: "Busy.")) {
            for try await batch in EventStream(from: inbox, interrupt: {}).batches { received += batch }
        }
        #expect(received == [1, 2])
    }
}
