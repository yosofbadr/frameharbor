import Foundation

/// Reassembles lines from a byte stream that is split at arbitrary points.
struct LineBuffer: Sendable {
    private var pending = Data()

    /// Returns the lines completed by `chunk`, without their terminators.
    mutating func append(_ chunk: Data) -> [Data] {
        pending.append(chunk)
        guard let lastNewline = pending.lastIndex(of: UInt8(ascii: "\n")) else { return [] }
        let complete = pending[..<lastNewline]
        pending = Data(pending[pending.index(after: lastNewline)...])
        return complete.split(separator: UInt8(ascii: "\n")).map { Data($0) }
    }

    /// Returns a last line that had no terminator.
    mutating func finish() -> Data? {
        defer { pending.removeAll() }
        return pending.isEmpty ? nil : pending
    }
}
