import Foundation

/// A running command line tool with its output as async streams.
final class ChildProcess: Sendable {
    let output: AsyncStream<Data>
    let errorOutput: AsyncStream<Data>
    private let process: Process
    private let exit: AsyncStream<Int32>

    init(executable: URL, arguments: [String]) throws {
        let process = Process()
        let standardOutput = Pipe()
        let standardError = Pipe()
        process.executableURL = executable
        process.arguments = arguments
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = standardOutput
        process.standardError = standardError
        process.qualityOfService = .userInitiated

        let (exit, exitContinuation) = AsyncStream.makeStream(of: Int32.self)
        process.terminationHandler = { process in
            exitContinuation.yield(process.terminationStatus)
            exitContinuation.finish()
        }

        self.process = process
        self.exit = exit
        output = Self.chunks(from: standardOutput.fileHandleForReading)
        errorOutput = Self.chunks(from: standardError.fileHandleForReading)
        try process.run()
    }

    func waitForExit() async -> Int32 {
        for await status in exit { return status }
        return -1
    }

    func interrupt() {
        if process.isRunning { process.interrupt() }
    }

    func terminate() {
        if process.isRunning { process.terminate() }
    }

    private static func chunks(from handle: FileHandle) -> AsyncStream<Data> {
        AsyncStream { continuation in
            handle.readabilityHandler = { handle in
                let data = handle.availableData
                if data.isEmpty {
                    handle.readabilityHandler = nil
                    continuation.finish()
                } else {
                    continuation.yield(data)
                }
            }
        }
    }
}

extension AsyncStream<Data> {
    func collect() async -> Data {
        var result = Data()
        for await chunk in self { result.append(chunk) }
        return result
    }
}
