import Foundation

struct Configuration: Codable, Hashable, Sendable {
    var destinations: [String]
    var layout: String
    var eject: Bool
    var mhl: Bool
}

struct Layout: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var name: String
    var template: String
    var example: String
}

struct LayoutToken: Codable, Hashable, Sendable, Identifiable {
    var token: String
    var description: String

    var id: String { token }
}

struct LayoutCatalog: Codable, Hashable, Sendable {
    var layouts: [Layout]
    var tokens: [LayoutToken]
}

struct LayoutCheck: Codable, Hashable, Sendable {
    var template: String
    var valid: Bool
    var example: String?
    var error: String?
}

struct EngineVersion: Codable, Hashable, Sendable {
    /// The CLI contract this app was written against.
    static let supportedContract = 1

    var version: String
    var contract: Int
}
