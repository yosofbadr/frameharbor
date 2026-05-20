import Foundation

/// A card, volume or folder that files can be ingested from.
struct Source: Codable, Hashable, Sendable, Identifiable {
    struct LastIngest: Codable, Hashable, Sendable {
        var jobId: String
        var finishedAt: Date
        var outcome: Outcome
    }

    var path: String
    var name: String
    var isCard: Bool
    var isVolume: Bool
    var camera: String?
    var filesystem: String?
    var totalBytes: Int64?
    var freeBytes: Int64?
    var readOnly: Bool
    /// Only in the list of sources. Scans and reports leave it out.
    var lastIngest: LastIngest?

    var id: String { path }
    var url: URL { URL(filePath: path, directoryHint: .isDirectory) }
}

extension Source {
    /// Stands in for a folder the engine has not looked at yet.
    init(folder path: String) {
        self.init(
            path: path, name: URL(filePath: path).lastPathComponent, isCard: false, isVolume: false,
            camera: nil, filesystem: nil, totalBytes: nil, freeBytes: nil, readOnly: false, lastIngest: nil)
    }
}

struct SourceList: Codable, Sendable {
    var sources: [Source]
}

enum MediaKind: String, Codable, Hashable, Sendable, CaseIterable {
    case raw, photo, video, audio, sidecar, other
}

struct Scan: Codable, Sendable {
    struct KindTotal: Codable, Hashable, Sendable {
        var kind: MediaKind
        var files: Int
        var bytes: Int64
        var extensions: [String]
    }

    struct CaptureRange: Codable, Hashable, Sendable {
        var from: Date
        var to: Date
    }

    struct Day: Codable, Hashable, Sendable {
        var date: String
        var files: Int
        var bytes: Int64
    }

    struct Skipped: Codable, Hashable, Sendable {
        var path: String
        var reason: String
    }

    struct Entry: Codable, Hashable, Sendable {
        var path: String
        var bytes: Int64
        var kind: MediaKind
        var captured: Date
    }

    var source: Source
    var files: Int
    var bytes: Int64
    var kinds: [KindTotal]
    var captured: CaptureRange?
    var days: [Day]
    var ignored: Int
    var skipped: [Skipped]
    var entries: [Entry]?
}
