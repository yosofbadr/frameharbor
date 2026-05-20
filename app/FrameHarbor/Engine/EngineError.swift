import Foundation

/// The error object the CLI prints with `--json`, or the app's own account of
/// why the CLI could not answer.
struct EngineError: Error, Hashable, Sendable {
    var code: String
    var message: String
    var problems: [Problem]?

    static let notReadable = "source_not_readable"
    static let invalidLayout = "invalid_layout"
    static let malformedOutput = "malformed_output"
    static let unavailable = "unavailable"
    static let cancelled = "cancelled"
}

extension EngineError: Codable {}

extension EngineError: LocalizedError {
    var errorDescription: String? { message }
}

extension EngineError {
    init(_ error: any Error) {
        self = error as? EngineError
            ?? EngineError(code: Self.unavailable, message: error.localizedDescription)
    }

    struct Envelope: Codable, Sendable {
        var error: EngineError
    }
}
