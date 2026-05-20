import Foundation

struct IngestProgress: Codable, Hashable, Sendable {
    enum Phase: String, Codable, Sendable {
        case copying, verifying, finishing
    }

    var phase: Phase
    var fraction: Double
    var filesDone: Int
    var filesTotal: Int
    var bytesCopied: Int64
    var bytesVerified: Int64
    var bytesTotal: Int64
    var bytesPerSec: Double?
    var etaSecs: Double?
    var current: String?
}

/// One line of `frameharbor ingest --json`.
enum IngestEvent: Decodable, Sendable {
    struct Started: Decodable, Sendable {
        var jobId: String
        var source: Source
        var destinations: [String]
        var layout: String
        var files: Int
        var bytes: Int64
    }

    struct SettledFile: Decodable, Sendable {
        var path: String
        var status: FileStatus
        var error: String?
    }

    case started(Started)
    case progress(IngestProgress)
    case file(SettledFile)
    case finished(Report)

    private enum CodingKeys: String, CodingKey {
        case event, report
    }

    private enum Name: String, Decodable {
        case started, progress, file, finished
    }

    init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        switch try container.decode(Name.self, forKey: .event) {
        case .started: self = .started(try Started(from: decoder))
        case .progress: self = .progress(try IngestProgress(from: decoder))
        case .file: self = .file(try SettledFile(from: decoder))
        case .finished: self = .finished(try container.decode(Report.self, forKey: .report))
        }
    }
}

/// One line of `frameharbor verify --json`.
enum VerifyEvent: Decodable, Sendable {
    struct Started: Decodable, Sendable {
        var jobIds: [String]
        var files: Int
        var bytes: Int64
    }

    struct Progress: Decodable, Hashable, Sendable {
        var fraction: Double
        var filesDone: Int
        var filesTotal: Int
        var bytesDone: Int64
        var bytesTotal: Int64
        var bytesPerSec: Double?
        var etaSecs: Double?
        var current: String?
    }

    struct Location: Decodable, Hashable, Sendable {
        var destination: String
        var path: String
    }

    struct Result: Decodable, Hashable, Sendable {
        var jobIds: [String]
        var checked: Int
        var ok: Int
        var missing: [Location]
        var mismatched: [Location]
        var unreachable: [String]
    }

    case started(Started)
    case progress(Progress)
    case finished(Result)

    private enum CodingKeys: String, CodingKey {
        case event, result
    }

    private enum Name: String, Decodable {
        case started, progress, finished
    }

    init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        switch try container.decode(Name.self, forKey: .event) {
        case .started: self = .started(try Started(from: decoder))
        case .progress: self = .progress(try Progress(from: decoder))
        case .finished: self = .finished(try container.decode(Result.self, forKey: .result))
        }
    }
}
