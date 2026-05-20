#if DEBUG
import Foundation

/// Answers every question from the repository's shared fixtures. Used by unit
/// tests and SwiftUI previews, which must not depend on a built CLI.
struct FixtureEngine: Engine {
    static let directory = URL(filePath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .appending(path: "fixtures")

    static func data(_ name: String) throws -> Data {
        try Data(contentsOf: directory.appending(path: name))
    }

    static func decode<Output: Decodable>(_ name: String, as type: Output.Type = Output.self) throws -> Output {
        try JSONDecoder.engine.decode(type, from: data(name))
    }

    static func events<Event: Decodable & Sendable>(_ name: String, as type: Event.Type = Event.self) throws -> [Event] {
        var buffer = LineBuffer()
        let lines = try buffer.append(data(name)) + [buffer.finish()].compactMap { $0 }
        return try lines.map { try EventDecoder<Event>().decode($0).get() }
    }

    func version() -> EngineVersion { EngineVersion(version: "0.1.0", contract: 1) }
    func sources() throws -> [Source] { try Self.decode("sources.json", as: SourceList.self).sources }
    func scan(_ path: String) throws -> Scan { try Self.decode("scan.json") }
    func plan(_ request: IngestRequest) throws -> Plan { try Self.decode("plan.json") }
    func ingest(_ request: IngestRequest) throws -> EventStream<IngestEvent> { try Self.stream("ingest.ndjson") }
    func jobs() throws -> [Job] { try Self.decode("status.json", as: JobList.self).jobs }
    func cancel(jobID: String) {}
    func history() throws -> [Report] { try Self.decode("history.json", as: History.self).reports }
    func report(jobID: String) throws -> Report { try Self.decode("report.json") }
    func verify(jobID: String) throws -> EventStream<VerifyEvent> { try Self.stream("verify.ndjson") }
    func configuration() throws -> Configuration { try Self.decode("config.json") }
    func save(_ configuration: Configuration) {}
    func layouts() throws -> LayoutCatalog { try Self.decode("layouts.json") }

    func checkLayout(_ template: String) throws -> LayoutCheck {
        let known = try layouts().layouts.first { $0.template == template }
        return LayoutCheck(
            template: template, valid: known != nil, example: known?.example,
            error: known == nil ? "Unknown token." : nil)
    }

    private static func stream<Event: Decodable & Sendable>(_ name: String) throws -> EventStream<Event> {
        let inbox = EventInbox<Event>()
        inbox.add(try events(name))
        inbox.finish()
        return EventStream(from: inbox, interrupt: {})
    }
}
#endif
