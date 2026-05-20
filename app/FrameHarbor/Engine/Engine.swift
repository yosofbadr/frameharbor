import Foundation

struct IngestRequest: Hashable, Sendable {
    var source: String
    var destinations: [String]
    var layout: String
    var name: String?
    var eject = false
}

/// Everything the app asks of the `frameharbor` command line tool.
protocol Engine: Sendable {
    func version() async throws -> EngineVersion
    func sources() async throws -> [Source]
    func scan(_ path: String) async throws -> Scan
    func plan(_ request: IngestRequest) async throws -> Plan
    func ingest(_ request: IngestRequest) throws -> EventStream<IngestEvent>
    func jobs() async throws -> [Job]
    func cancel(jobID: String) async throws
    func history() async throws -> [Report]
    func report(jobID: String) async throws -> Report
    func verify(jobID: String) throws -> EventStream<VerifyEvent>
    func configuration() async throws -> Configuration
    func save(_ configuration: Configuration) async throws
    func layouts() async throws -> LayoutCatalog
    func checkLayout(_ template: String) async throws -> LayoutCheck
}

extension JSONDecoder {
    static var engine: JSONDecoder {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        decoder.dateDecodingStrategy = .iso8601
        return decoder
    }
}
