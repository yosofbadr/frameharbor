import Foundation

/// Runs the `frameharbor` binary and decodes what it prints.
struct CommandLineEngine: Engine {
    let executable: URL

    /// The development override if set, else the copy bundled with the app.
    static func locate(
        environment: [String: String] = ProcessInfo.processInfo.environment,
        bundle: Bundle = .main
    ) -> URL? {
        let candidate = environment["FRAMEHARBOR_CLI"].map { URL(filePath: $0) }
            ?? bundle.bundleURL.appending(path: "Contents/Helpers/frameharbor")
        return FileManager.default.isExecutableFile(atPath: candidate.path) ? candidate : nil
    }

    func version() async throws -> EngineVersion {
        try await run(["version"])
    }

    func sources() async throws -> [Source] {
        try await run(["sources"], as: SourceList.self).sources
    }

    func scan(_ path: String) async throws -> Scan {
        try await run(["scan", path, "--files"])
    }

    func plan(_ request: IngestRequest) async throws -> Plan {
        try await run(["plan"] + request.arguments)
    }

    func ingest(_ request: IngestRequest) throws -> EventStream<IngestEvent> {
        try stream(["ingest"] + request.arguments + (request.eject ? ["--eject"] : []))
    }

    func jobs() async throws -> [Job] {
        try await run(["status"], as: JobList.self).jobs
    }

    func cancel(jobID: String) async throws {
        try await perform(["cancel", jobID])
    }

    func history() async throws -> [Report] {
        try await run(["history"], as: History.self).reports
    }

    func report(jobID: String) async throws -> Report {
        try await run(["show", jobID])
    }

    func verify(jobID: String) throws -> EventStream<VerifyEvent> {
        try stream(["verify", jobID])
    }

    func configuration() async throws -> Configuration {
        try await run(["config", "show"])
    }

    func save(_ configuration: Configuration) async throws {
        try await perform(["config", "set", "destinations"] + configuration.destinations)
        try await perform(["config", "set", "layout", configuration.layout])
        try await perform(["config", "set", "eject", String(configuration.eject)])
        try await perform(["config", "set", "mhl", String(configuration.mhl)])
    }

    func layouts() async throws -> LayoutCatalog {
        try await run(["layouts"])
    }

    func checkLayout(_ template: String) async throws -> LayoutCheck {
        try await run(["layouts", "--check=\(template)"])
    }
}

extension IngestRequest {
    fileprivate var arguments: [String] {
        var arguments = [source]
        for destination in destinations { arguments += ["--to", destination] }
        // Joined with "=" so that free text starting with a dash is not read as an option.
        arguments.append("--layout=\(layout)")
        if let name { arguments.append("--name=\(name)") }
        return arguments
    }
}

extension CommandLineEngine {
    @concurrent
    private func run<Output: Decodable & Sendable>(
        _ arguments: [String], as type: Output.Type = Output.self
    ) async throws -> Output {
        let data = try await perform(arguments)
        do {
            return try JSONDecoder.engine.decode(type, from: data)
        } catch {
            throw EngineError(
                code: EngineError.malformedOutput,
                message: "The frameharbor tool gave an answer this version of the app cannot read.")
        }
    }

    @concurrent
    @discardableResult
    private func perform(_ arguments: [String]) async throws -> Data {
        try Task.checkCancellation()
        let process = try ChildProcess(executable: executable, arguments: arguments + ["--json"])
        let (output, errorOutput) = await withTaskCancellationHandler {
            async let output = process.output.collect()
            async let errorOutput = process.errorOutput.collect()
            return await (output, errorOutput)
        } onCancel: {
            process.terminate()
        }
        let status = await process.waitForExit()
        try Task.checkCancellation()
        guard status == 0 else {
            throw Self.failure(status: status, output: output, errorOutput: errorOutput)
        }
        return output
    }

    private func stream<Event: Decodable & Sendable>(_ arguments: [String]) throws -> EventStream<Event> {
        let process = try ChildProcess(executable: executable, arguments: arguments + ["--json"])
        let inbox = EventInbox<Event>()
        Task.detached(priority: .userInitiated) {
            async let errorOutput = process.errorOutput.collect()
            let decoder = EventDecoder<Event>()
            var buffer = LineBuffer()
            var failure: EngineError?
            func handle(_ lines: [Data]) {
                var events: [Event] = []
                for line in lines {
                    switch decoder.decode(line) {
                    case .success(let event): events.append(event)
                    case .failure(let error): failure = error
                    }
                }
                inbox.add(events)
            }
            for await chunk in process.output { handle(buffer.append(chunk)) }
            if let line = buffer.finish() { handle([line]) }
            let status = await process.waitForExit()
            // Exit code 1 also means "ran to the end, and some files failed",
            // which the last event has already said. The consumer decides.
            if status != 0, failure == nil {
                failure = Self.failure(status: status, output: Data(), errorOutput: await errorOutput)
            }
            inbox.finish(throwing: failure)
        }
        return EventStream(from: inbox, interrupt: { process.interrupt() })
    }

    private static func failure(status: Int32, output: Data, errorOutput: Data) -> EngineError {
        if let envelope = try? JSONDecoder.engine.decode(EngineError.Envelope.self, from: output) {
            return envelope.error
        }
        let message = String(decoding: errorOutput, as: UTF8.self)
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .replacing(#/^error: /#, with: "")
        return EngineError(
            code: EngineError.unavailable,
            message: message.isEmpty ? "The frameharbor tool stopped with exit code \(status)." : message)
    }
}

/// Decodes one NDJSON line into an event, or into the error it reports.
struct EventDecoder<Event: Decodable & Sendable>: Sendable {
    func decode(_ line: Data) -> Result<Event, EngineError> {
        let decoder = JSONDecoder.engine
        do {
            return .success(try decoder.decode(Event.self, from: line))
        } catch {
            if let envelope = try? decoder.decode(EngineError.Envelope.self, from: line) {
                return .failure(envelope.error)
            }
            return .failure(EngineError(
                code: EngineError.malformedOutput,
                message: "The frameharbor tool sent an update this version of the app cannot read."))
        }
    }
}
