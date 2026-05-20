import Foundation

enum Outcome: String, Codable, Hashable, Sendable {
    case verified, incomplete, cancelled, failed
}

enum FileStatus: String, Codable, Hashable, Sendable {
    case verified, existing, failed
}

/// What the engine keeps about a finished ingest. `files` is only present in a
/// full report, not in history or in the `finished` event.
struct Report: Codable, Sendable, Identifiable {
    struct Destination: Codable, Hashable, Sendable {
        var path: String
        var verified: FileTotal
        var existing: FileTotal
        var failed: FileTotal
        /// ASC MHL manifests, relative to `path`. Reports from before the
        /// engine wrote them have none.
        var mhl: [String]?
        var mhlError: String?
    }

    struct Totals: Codable, Hashable, Sendable {
        var files: Int
        var bytes: Int64
        var verified: Int
        var existing: Int
        var failed: Int
    }

    struct Copy: Codable, Hashable, Sendable {
        var destination: Int
        var to: String
        var status: FileStatus
        var error: String?
    }

    struct File: Codable, Hashable, Sendable {
        var path: String
        var bytes: Int64
        var kind: MediaKind
        var captured: Date
        var hash: String?
        var copies: [Copy]
    }

    var version: Int
    var jobId: String
    var startedAt: Date
    var finishedAt: Date
    var durationSecs: Double
    var outcome: Outcome
    var error: String?
    var source: Source
    var destinations: [Destination]
    var layout: String
    var name: String?
    var totals: Totals
    var bytesPerSec: Double?
    var hash: String
    var ejected: Bool
    /// Files that appeared on the source during the ingest, or nil when it
    /// could not be read again.
    var addedFiles: Int?
    var files: [File]?

    var id: String { jobId }
}

struct History: Codable, Sendable {
    var reports: [Report]
}

struct Job: Codable, Hashable, Sendable, Identifiable {
    var jobId: String
    var pid: Int32
    var startedAt: Date
    var source: Source
    var destinations: [String]
    var progress: IngestProgress?

    var id: String { jobId }
}

struct JobList: Codable, Sendable {
    var jobs: [Job]
}
