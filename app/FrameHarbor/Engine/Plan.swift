import Foundation

struct FileTotal: Codable, Hashable, Sendable {
    var files: Int
    var bytes: Int64
}

struct Problem: Codable, Hashable, Sendable {
    var code: String
    var message: String
    var destination: String?
}

struct Plan: Codable, Sendable {
    struct Destination: Codable, Hashable, Sendable {
        var path: String
        var freeBytes: Int64?
        var copy: FileTotal
        var existing: FileTotal
        var enoughSpace: Bool
    }

    struct Folder: Codable, Hashable, Sendable {
        var path: String
        var files: Int
        var bytes: Int64
    }

    struct Entry: Codable, Hashable, Sendable {
        var path: String
        var to: String
        var bytes: Int64
        var kind: MediaKind
    }

    var source: Source
    var layout: String
    var name: String?
    var files: Int
    var bytes: Int64
    var destinations: [Destination]
    var folders: [Folder]
    var problems: [Problem]
    var ready: Bool
    var entries: [Entry]?
}
