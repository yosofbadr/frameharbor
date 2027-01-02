import Foundation

#if canImport(SwiftUI) && canImport(AppKit)
import AppKit
import SwiftUI
#endif

public struct AppPulseConfig: Sendable {
    public let app: String
    public let processName: String
    public let appVersion: String
    public let defaultTelemetryEnabled: Bool
    public let feedbackURL: URL
    public let appEventURL: URL
    public let posthogCaptureURL: URL
    public let posthogToken: String
    public let userDefaultsSuiteName: String?

    public init(
        app: String,
        processName: String,
        appVersion: String = AppPulseConfig.defaultAppVersion(),
        defaultTelemetryEnabled: Bool = false,
        feedbackURL: URL = URL(string: "https://ping.yosofbadr.com/feedback")!,
        appEventURL: URL = URL(string: "https://ping.yosofbadr.com/app-event")!,
        posthogCaptureURL: URL = URL(string: "https://eu.i.posthog.com/capture/")!,
        posthogToken: String = "phc_wv74SLonP2FELduznWuMj5VTZ2ftJHpmHkX43qk3ULSv",
        userDefaultsSuiteName: String? = nil
    ) {
        self.app = app
        self.processName = processName
        self.appVersion = appVersion
        self.defaultTelemetryEnabled = defaultTelemetryEnabled
        self.feedbackURL = feedbackURL
        self.appEventURL = appEventURL
        self.posthogCaptureURL = posthogCaptureURL
        self.posthogToken = posthogToken
        self.userDefaultsSuiteName = userDefaultsSuiteName
    }

    public static func defaultAppVersion(bundle: Bundle = .main) -> String {
        let short = (bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String)?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let build = (bundle.object(forInfoDictionaryKey: "CFBundleVersion") as? String)?
            .trimmingCharacters(in: .whitespacesAndNewlines)

        switch (short, build) {
        case let (s?, b?) where !s.isEmpty && !b.isEmpty && s != b:
            return "\(s) (\(b))"
        case let (s?, _) where !s.isEmpty:
            return s
        case let (_, b?) where !b.isEmpty:
            return b
        default:
            return "0.0.0"
        }
    }
}

public struct CrashReportSummary: Sendable, Codable, Equatable {
    public let fileName: String
    public let capturedAt: String
    public let exceptionType: String
    public let terminationReason: String
    public let summary: String

    public init(
        fileName: String,
        capturedAt: String,
        exceptionType: String,
        terminationReason: String,
        summary: String
    ) {
        self.fileName = fileName
        self.capturedAt = capturedAt
        self.exceptionType = exceptionType
        self.terminationReason = terminationReason
        self.summary = summary
    }
}

public enum AppPulseError: Error, LocalizedError, Equatable, Sendable {
    case emptyMessage
    case invalidResponse
    case httpError(statusCode: Int)

    public var errorDescription: String? {
        switch self {
        case .emptyMessage:
            return "Please enter a message before sending."
        case .invalidResponse:
            return "The server returned an unexpected response."
        case .httpError(let statusCode):
            return "Request failed with HTTP status \(statusCode)."
        }
    }
}

public final class AppPulse: @unchecked Sendable {
    public typealias Transport = @Sendable (URLRequest) async throws -> (Data, URLResponse)

    public let config: AppPulseConfig

    private let lock = NSLock()
    private let userDefaults: UserDefaults
    private let transport: Transport
    private let environment: [String: String]
    private let now: @Sendable () -> Date
    private var _lastErrorContext: String?
    private var pendingTasks: [UUID: Task<Void, Never>] = [:]

    // Shared ephemeral session avoids persisting cookies or caches and avoids leaking sessions per instance.
    private static let defaultSession: URLSession = {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForRequest = 5
        configuration.timeoutIntervalForResource = 5
        configuration.waitsForConnectivity = false
        configuration.httpCookieAcceptPolicy = .never
        configuration.urlCache = nil
        return URLSession(configuration: configuration)
    }()

    private static let userPathRegex: NSRegularExpression = {
        // Matches /Users/<username> up to the next path separator, whitespace, or closing punctuation.
        try! NSRegularExpression(pattern: #"/Users/[^/\s"'\\,;:\)\]\}>]+"#)
    }()

    public init(
        config: AppPulseConfig,
        userDefaults: UserDefaults? = nil,
        session: URLSession? = nil,
        transport: Transport? = nil,
        environment: [String: String] = ProcessInfo.processInfo.environment,
        now: @escaping @Sendable () -> Date = { Date() }
    ) {
        self.config = config
        if let userDefaults {
            self.userDefaults = userDefaults
        } else if let suiteName = config.userDefaultsSuiteName, let suite = UserDefaults(suiteName: suiteName) {
            self.userDefaults = suite
        } else {
            self.userDefaults = .standard
        }

        if let transport {
            self.transport = transport
        } else {
            let activeSession = session ?? Self.defaultSession
            self.transport = { request in
                try await activeSession.data(for: request)
            }
        }

        self.environment = environment
        self.now = now
    }

    public var isTelemetryEnabled: Bool {
        get {
            lock.withLock {
                if userDefaults.object(forKey: telemetryEnabledKey) == nil {
                    return config.defaultTelemetryEnabled
                }
                return userDefaults.bool(forKey: telemetryEnabledKey)
            }
        }
        set {
            lock.withLock {
                userDefaults.set(newValue, forKey: telemetryEnabledKey)
            }
        }
    }

    public var isSuppressedByEnvironment: Bool {
        if environment["DO_NOT_TRACK"] == "1" {
            return true
        }
        if let ci = environment["CI"]?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased(),
           ci == "true" || ci == "1" {
            return true
        }
        return false
    }

    public var installCohort: String {
        lock.withLock {
            if let existing = userDefaults.string(forKey: installCohortKey), !existing.isEmpty {
                return existing
            }
            let cohort = Self.isoWeekString(from: now())
            userDefaults.set(cohort, forKey: installCohortKey)
            return cohort
        }
    }

    public var osVersion: String {
        let v = ProcessInfo.processInfo.operatingSystemVersion
        return "\(v.majorVersion).\(v.minorVersion).\(v.patchVersion)"
    }

    public var lastErrorContext: String? {
        lock.withLock { _lastErrorContext }
    }

    public func track(_ event: String, properties: [String: String] = [:]) {
        guard canSendTelemetry else { return }

        let sanitizedEvent = Self.sanitize(event, preserveNewlines: false)
        guard !sanitizedEvent.isEmpty else { return }

        let sanitizedProps = Self.sanitizeDictionary(properties)
        let cohort = installCohort
        let distinctID = dailyDistinctID()
        let currentOSVersion = osVersion

        let appEventPayload = AppEventPayload(
            app: config.app,
            event: sanitizedEvent,
            cohort: cohort,
            appVersion: config.appVersion,
            osVersion: currentOSVersion,
            props: sanitizedProps
        )

        var phProperties: [String: JSONValue] = [:]
        for (key, value) in sanitizedProps {
            phProperties[key] = .string(value)
        }
        phProperties["app"] = .string(config.app)
        phProperties["cohort"] = .string(cohort)
        phProperties["app_version"] = .string(config.appVersion)
        phProperties["os_version"] = .string(currentOSVersion)
        phProperties["$lib"] = .string("app-pulse-swift")

        let posthogPayload = PostHogCapturePayload(
            apiKey: config.posthogToken,
            event: sanitizedEvent,
            distinctID: distinctID,
            properties: phProperties
        )

        enqueueBestEffortSend(payload: appEventPayload, to: config.appEventURL)
        enqueueBestEffortSend(payload: posthogPayload, to: config.posthogCaptureURL)
    }

    public func recordDailyActiveIfNeeded() {
        guard canSendTelemetry else { return }

        let today = Self.utcDayString(from: now())
        let shouldSend = lock.withLock { () -> Bool in
            if userDefaults.string(forKey: lastDailyActiveDayKey) == today {
                return false
            }
            userDefaults.set(today, forKey: lastDailyActiveDayKey)
            return true
        }

        if shouldSend {
            track("app_active")
        }
    }

    public func captureError(_ error: Error, context: String, properties: [String: String] = [:]) {
        let sanitizedContext = Self.sanitize(context, preserveNewlines: false)
        let (errorType, errorValue) = Self.describeError(error)
        let contextSummary = sanitizedContext.isEmpty
            ? "\(errorType): \(errorValue)"
            : "\(sanitizedContext) — \(errorType): \(errorValue)"

        lock.withLock {
            _lastErrorContext = contextSummary
        }

        guard canSendTelemetry else { return }

        let sanitizedProps = Self.sanitizeDictionary(properties)
        let cohort = installCohort
        let distinctID = dailyDistinctID()
        let currentOSVersion = osVersion

        var eventProps = sanitizedProps
        eventProps["context"] = sanitizedContext
        eventProps["error_type"] = errorType
        eventProps["error_value"] = errorValue

        let appEventPayload = AppEventPayload(
            app: config.app,
            event: "app_error",
            cohort: cohort,
            appVersion: config.appVersion,
            osVersion: currentOSVersion,
            props: eventProps
        )

        var phProperties: [String: JSONValue] = [:]
        for (key, value) in sanitizedProps {
            phProperties[key] = .string(value)
        }
        phProperties["$exception_list"] = .array([
            .object([
                "type": .string(errorType),
                "value": .string(errorValue),
            ]),
        ])
        phProperties["app"] = .string(config.app)
        phProperties["cohort"] = .string(cohort)
        phProperties["context"] = .string(sanitizedContext)
        phProperties["app_version"] = .string(config.appVersion)
        phProperties["os_version"] = .string(currentOSVersion)
        phProperties["$lib"] = .string("app-pulse-swift")

        let posthogPayload = PostHogCapturePayload(
            apiKey: config.posthogToken,
            event: "$exception",
            distinctID: distinctID,
            properties: phProperties
        )

        enqueueBestEffortSend(payload: appEventPayload, to: config.appEventURL)
        enqueueBestEffortSend(payload: posthogPayload, to: config.posthogCaptureURL)
    }

    public func latestCrashSummary(
        in directory: URL? = nil,
        maxAgeDays: Int = 7
    ) -> CrashReportSummary? {
        let targetDir = directory ?? FileManager.default
            .homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Logs/DiagnosticReports", isDirectory: true)

        let resourceKeys: Set<URLResourceKey> = [.contentModificationDateKey, .creationDateKey, .isRegularFileKey]
        guard let files = try? FileManager.default.contentsOfDirectory(
            at: targetDir,
            includingPropertiesForKeys: Array(resourceKeys),
            options: [.skipsHiddenFiles]
        ) else {
            return nil
        }

        let cutoffDate = now().addingTimeInterval(-TimeInterval(max(0, maxAgeDays)) * 86_400)
        let prefix = config.processName

        let candidates: [(url: URL, modified: Date)] = files.compactMap { url in
            let name = url.lastPathComponent
            guard name.hasPrefix(prefix), name.hasSuffix(".ips") else { return nil }
            let values = try? url.resourceValues(forKeys: resourceKeys)
            if values?.isRegularFile == false { return nil }
            let modified = values?.contentModificationDate ?? values?.creationDate ?? .distantPast
            guard modified >= cutoffDate else { return nil }
            return (url, modified)
        }
        .sorted { lhs, rhs in
            if lhs.modified != rhs.modified {
                return lhs.modified > rhs.modified
            }
            return lhs.url.lastPathComponent > rhs.url.lastPathComponent
        }

        for candidate in candidates {
            if let summary = Self.parseCrashReport(at: candidate.url, fallbackDate: candidate.modified) {
                return summary
            }
        }
        return nil
    }

    public func diagnosticPayload(
        includeCrash: Bool = true,
        errorContext: String? = nil,
        extra: [String: String] = [:],
        crashDirectory: URL? = nil
    ) -> [String: String] {
        var diagnostics = Self.sanitizeDictionary(extra)
        diagnostics["app"] = config.app
        diagnostics["app_version"] = config.appVersion
        diagnostics["os_version"] = osVersion
        diagnostics["cohort"] = installCohort

        let resolvedErrorContext = errorContext?.trimmingCharacters(in: .whitespacesAndNewlines)
        let effectiveError = (resolvedErrorContext?.isEmpty == false) ? resolvedErrorContext : lastErrorContext
        if let effectiveError, !effectiveError.isEmpty {
            diagnostics["error_context"] = Self.sanitize(effectiveError, preserveNewlines: true)
        }

        if includeCrash, let crash = latestCrashSummary(in: crashDirectory) {
            diagnostics["crash_file"] = crash.fileName
            diagnostics["crash_captured_at"] = crash.capturedAt
            diagnostics["crash_exception"] = crash.exceptionType
            diagnostics["crash_termination"] = crash.terminationReason
            diagnostics["crash_summary"] = crash.summary
        }

        return diagnostics
    }

    public func previewFeedbackJSON(
        message: String = "",
        email: String? = nil,
        includeDiagnostics: Bool = true,
        errorContext: String? = nil,
        extra: [String: String] = [:],
        crashDirectory: URL? = nil
    ) -> String {
        let payload = buildFeedbackPayload(
            message: message,
            email: email,
            includeDiagnostics: includeDiagnostics,
            errorContext: errorContext,
            extra: extra,
            crashDirectory: crashDirectory
        )
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        guard let data = try? encoder.encode(payload),
              let json = String(data: data, encoding: .utf8) else {
            return "{}"
        }
        return json
    }

    public func sendFeedback(
        message: String,
        email: String? = nil,
        includeDiagnostics: Bool = true,
        errorContext: String? = nil,
        extra: [String: String] = [:],
        crashDirectory: URL? = nil
    ) async throws {
        let trimmed = message.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            throw AppPulseError.emptyMessage
        }

        let payload = buildFeedbackPayload(
            message: trimmed,
            email: email,
            includeDiagnostics: includeDiagnostics,
            errorContext: errorContext,
            extra: extra,
            crashDirectory: crashDirectory
        )

        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        let body = try encoder.encode(payload)

        var request = URLRequest(url: config.feedbackURL)
        request.httpMethod = "POST"
        request.timeoutInterval = 15
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = body

        let (_, response) = try await transport(request)
        guard let http = response as? HTTPURLResponse else {
            throw AppPulseError.invalidResponse
        }
        guard (200..<300).contains(http.statusCode) else {
            throw AppPulseError.httpError(statusCode: http.statusCode)
        }
    }

    public func flush() async {
        while true {
            let currentTasks = lock.withLock { Array(pendingTasks.values) }
            if currentTasks.isEmpty { return }
            for task in currentTasks {
                await task.value
            }
        }
    }

    public static func sanitize(_ string: String, preserveNewlines: Bool = true) -> String {
        let normalized = string.replacingOccurrences(of: "\r\n", with: "\n")
        let fullRange = NSRange(normalized.startIndex..<normalized.endIndex, in: normalized)
        let pathRedacted = userPathRegex.stringByReplacingMatches(
            in: normalized,
            options: [],
            range: fullRange,
            withTemplate: "/Users/<user>"
        )

        var scalars = String.UnicodeScalarView()
        scalars.reserveCapacity(pathRedacted.unicodeScalars.count)
        for scalar in pathRedacted.unicodeScalars {
            if scalar == "\n" {
                if preserveNewlines {
                    scalars.append(scalar)
                }
                continue
            }
            if CharacterSet.controlCharacters.contains(scalar) {
                continue
            }
            scalars.append(scalar)
        }
        return String(scalars)
    }

    // MARK: - Internal helpers

    internal var currentDailyDistinctIDForTesting: String {
        dailyDistinctID()
    }

    private var canSendTelemetry: Bool {
        isTelemetryEnabled && !isSuppressedByEnvironment
    }

    private var keyPrefix: String { "appPulse.\(config.app)" }
    private var telemetryEnabledKey: String { "\(keyPrefix).telemetryEnabled" }
    private var installCohortKey: String { "\(keyPrefix).installCohort" }
    private var dailyDistinctDayKey: String { "\(keyPrefix).dailyDistinctDay" }
    private var dailyDistinctIDKey: String { "\(keyPrefix).dailyDistinctID" }
    private var lastDailyActiveDayKey: String { "\(keyPrefix).lastDailyActiveDay" }

    private func dailyDistinctID() -> String {
        let today = Self.utcDayString(from: now())
        return lock.withLock {
            if userDefaults.string(forKey: dailyDistinctDayKey) == today,
               let existing = userDefaults.string(forKey: dailyDistinctIDKey),
               !existing.isEmpty {
                return existing
            }
            let fresh = UUID().uuidString.lowercased()
            userDefaults.set(today, forKey: dailyDistinctDayKey)
            userDefaults.set(fresh, forKey: dailyDistinctIDKey)
            return fresh
        }
    }

    private func buildFeedbackPayload(
        message: String,
        email: String?,
        includeDiagnostics: Bool,
        errorContext: String?,
        extra: [String: String],
        crashDirectory: URL?
    ) -> FeedbackPayload {
        let cleanedEmail = email?.trimmingCharacters(in: .whitespacesAndNewlines)
        let resolvedEmail = (cleanedEmail?.isEmpty == false)
            ? Self.sanitize(cleanedEmail!, preserveNewlines: false)
            : nil

        let diagnostics: [String: String]? = includeDiagnostics
            ? diagnosticPayload(
                includeCrash: true,
                errorContext: errorContext,
                extra: extra,
                crashDirectory: crashDirectory
            )
            : nil

        return FeedbackPayload(
            app: config.app,
            source: "mac-app",
            message: Self.sanitize(message.trimmingCharacters(in: .whitespacesAndNewlines), preserveNewlines: true),
            email: resolvedEmail,
            appVersion: config.appVersion,
            osVersion: osVersion,
            diagnostics: diagnostics
        )
    }

    private func enqueueBestEffortSend<T: Encodable & Sendable>(payload: T, to url: URL) {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        guard let body = try? encoder.encode(payload) else { return }

        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.timeoutInterval = 5
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = body

        let taskID = UUID()
        let activeTransport = transport
        let task = Task.detached(priority: .utility) { [weak self] in
            defer {
                self?.removePendingTask(taskID)
            }
            _ = try? await activeTransport(request)
        }

        lock.withLock {
            pendingTasks[taskID] = task
        }
    }

    private func removePendingTask(_ id: UUID) {
        lock.withLock {
            _ = pendingTasks.removeValue(forKey: id)
        }
    }

    private static func sanitizeDictionary(_ dict: [String: String]) -> [String: String] {
        var result: [String: String] = [:]
        result.reserveCapacity(dict.count)
        for (key, value) in dict {
            let cleanKey = sanitize(key, preserveNewlines: false)
            guard !cleanKey.isEmpty else { continue }
            result[cleanKey] = sanitize(value, preserveNewlines: false)
        }
        return result
    }

    private static func describeError(_ error: Error) -> (type: String, value: String) {
        let typeName = sanitize(String(describing: type(of: error)), preserveNewlines: false)
        let rawMessage: String
        if let localized = error as? LocalizedError,
           let description = localized.errorDescription,
           !description.isEmpty {
            rawMessage = description
        } else if type(of: error) == NSError.self {
            rawMessage = error.localizedDescription
        } else {
            let described = String(describing: error)
            rawMessage = described.isEmpty ? error.localizedDescription : described
        }
        return (typeName, sanitize(rawMessage, preserveNewlines: false))
    }

    private static func utcCalendar(identifier: Calendar.Identifier) -> Calendar {
        var calendar = Calendar(identifier: identifier)
        calendar.timeZone = TimeZone(secondsFromGMT: 0)!
        return calendar
    }

    private static func isoWeekString(from date: Date) -> String {
        let calendar = utcCalendar(identifier: .iso8601)
        let year = calendar.component(.yearForWeekOfYear, from: date)
        let week = calendar.component(.weekOfYear, from: date)
        return String(format: "%04d-W%02d", year, week)
    }

    private static func utcDayString(from date: Date) -> String {
        let calendar = utcCalendar(identifier: .gregorian)
        let components = calendar.dateComponents([.year, .month, .day], from: date)
        return String(
            format: "%04d-%02d-%02d",
            components.year ?? 1970,
            components.month ?? 1,
            components.day ?? 1
        )
    }

    private static func parseCrashReport(at url: URL, fallbackDate: Date) -> CrashReportSummary? {
        guard let rawData = try? Data(contentsOf: url),
              let content = String(data: rawData, encoding: .utf8) else {
            return nil
        }

        let (header, payload) = splitIPSJSON(content)
        guard let payload else { return nil }

        let capturedAtRaw = (payload["captureTime"] as? String)
            ?? (header?["timestamp"] as? String)
            ?? ISO8601DateFormatter().string(from: fallbackDate)

        let exceptionDict = payload["exception"] as? [String: Any]
        let exceptionTypeRaw: String = {
            let base = exceptionDict?["type"] as? String
            let signal = exceptionDict?["signal"] as? String
            let subtype = exceptionDict?["subtype"] as? String
            switch (base, signal, subtype) {
            case let (b?, s?, sub?) where !sub.isEmpty:
                return "\(b) (\(s)) — \(sub)"
            case let (b?, s?, _):
                return "\(b) (\(s))"
            case let (b?, _, _):
                return b
            default:
                return "Unknown"
            }
        }()

        let terminationDict = payload["termination"] as? [String: Any]
        let terminationRaw: String = {
            let namespace = terminationDict?["namespace"] as? String
            let indicator = terminationDict?["indicator"] as? String
            let reasons = (terminationDict?["reasons"] as? [String])?.joined(separator: "; ")
            var parts: [String] = []
            if let namespace, !namespace.isEmpty { parts.append(namespace) }
            if let indicator, !indicator.isEmpty { parts.append(indicator) }
            if let reasons, !reasons.isEmpty { parts.append(reasons) }
            return parts.isEmpty ? "None" : parts.joined(separator: ": ")
        }()

        let imageNames: [String] = (payload["usedImages"] as? [[String: Any]] ?? []).map { image in
            if let name = image["name"] as? String, !name.isEmpty {
                return name
            }
            if let path = image["path"] as? String, !path.isEmpty {
                return URL(fileURLWithPath: path).lastPathComponent
            }
            return "unknown"
        }

        let threads = payload["threads"] as? [[String: Any]] ?? []
        let crashedThread: [String: Any]? = {
            if let index = payload["faultingThread"] as? Int, threads.indices.contains(index) {
                return threads[index]
            }
            return threads.first(where: { ($0["triggered"] as? Bool) == true }) ?? threads.first
        }()

        var frameLines: [String] = []
        if let frames = crashedThread?["frames"] as? [[String: Any]] {
            for (idx, frame) in frames.prefix(12).enumerated() {
                let imageName: String
                if let imageIndex = frame["imageIndex"] as? Int, imageNames.indices.contains(imageIndex) {
                    imageName = imageNames[imageIndex]
                } else {
                    imageName = "unknown"
                }

                var line = "#\(idx) \(imageName)"
                if let symbol = frame["symbol"] as? String, !symbol.isEmpty {
                    line += " \(symbol)"
                    if let offset = frame["symbolLocation"] as? Int {
                        line += " + \(offset)"
                    }
                } else if let imageOffset = frame["imageOffset"] as? Int {
                    line += " + \(imageOffset)"
                }

                if let sourceFile = frame["sourceFile"] as? String, !sourceFile.isEmpty {
                    if let sourceLine = frame["sourceLine"] as? Int {
                        line += " (\(sourceFile):\(sourceLine))"
                    } else {
                        line += " (\(sourceFile))"
                    }
                }
                frameLines.append(line)
            }
        }

        var summarySections: [String] = [
            "Exception: \(exceptionTypeRaw)",
            "Termination: \(terminationRaw)",
        ]
        if !frameLines.isEmpty {
            summarySections.append("Crashed Thread:\n" + frameLines.joined(separator: "\n"))
        }

        let sanitizedSummary = sanitize(summarySections.joined(separator: "\n"), preserveNewlines: true)
        let cappedSummary = sanitizedSummary.count > 1500
            ? String(sanitizedSummary.prefix(1500))
            : sanitizedSummary

        return CrashReportSummary(
            fileName: sanitize(url.lastPathComponent, preserveNewlines: false),
            capturedAt: sanitize(capturedAtRaw, preserveNewlines: false),
            exceptionType: sanitize(exceptionTypeRaw, preserveNewlines: false),
            terminationReason: sanitize(terminationRaw, preserveNewlines: false),
            summary: cappedSummary
        )
    }

    // Apple .ips v2 files concatenate a one-line JSON header and a second JSON body object.
    private static func splitIPSJSON(_ content: String) -> ([String: Any]?, [String: Any]?) {
        let trimmed = content.trimmingCharacters(in: .whitespacesAndNewlines)
        if let data = trimmed.data(using: .utf8),
           let single = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
            return (nil, single)
        }

        guard let newlineIndex = trimmed.firstIndex(of: "\n") else {
            return (nil, nil)
        }

        let headerSlice = String(trimmed[..<newlineIndex]).trimmingCharacters(in: .whitespacesAndNewlines)
        let bodySlice = String(trimmed[trimmed.index(after: newlineIndex)...])
            .trimmingCharacters(in: .whitespacesAndNewlines)

        let header = headerSlice.data(using: .utf8)
            .flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
        let body = bodySlice.data(using: .utf8)
            .flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }

        return (header, body)
    }
}

// MARK: - Wire Payloads

private enum JSONValue: Encodable, Sendable {
    case string(String)
    case array([JSONValue])
    case object([String: JSONValue])

    func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case .string(let value):
            try container.encode(value)
        case .array(let value):
            try container.encode(value)
        case .object(let value):
            try container.encode(value)
        }
    }
}

private struct AppEventPayload: Encodable, Sendable {
    let app: String
    let event: String
    let cohort: String
    let appVersion: String
    let osVersion: String
    let props: [String: String]

    enum CodingKeys: String, CodingKey {
        case app
        case event
        case cohort
        case appVersion = "app_version"
        case osVersion = "os_version"
        case props
    }
}

private struct PostHogCapturePayload: Encodable, Sendable {
    let apiKey: String
    let event: String
    let distinctID: String
    let properties: [String: JSONValue]

    enum CodingKeys: String, CodingKey {
        case apiKey = "api_key"
        case event
        case distinctID = "distinct_id"
        case properties
    }
}

private struct FeedbackPayload: Encodable, Sendable {
    let app: String
    let source: String
    let message: String
    let email: String?
    let appVersion: String
    let osVersion: String
    let diagnostics: [String: String]?

    enum CodingKeys: String, CodingKey {
        case app
        case source
        case message
        case email
        case appVersion = "app_version"
        case osVersion = "os_version"
        case diagnostics
    }
}

// MARK: - SwiftUI Components

#if canImport(SwiftUI) && canImport(AppKit)

public struct AppPulseFeedbackSheet: View {
    private let pulse: AppPulse
    private let initialErrorContext: String?
    private let onDismiss: (() -> Void)?

    @Environment(\.dismiss) private var dismiss
    @State private var message: String = ""
    @State private var email: String = ""
    @State private var includeDiagnostics: Bool = true
    @State private var showDataPreview: Bool = false
    @State private var isSending: Bool = false
    @State private var didSend: Bool = false
    @State private var errorMessage: String?

    public init(
        pulse: AppPulse,
        initialErrorContext: String? = nil,
        onDismiss: (() -> Void)? = nil
    ) {
        self.pulse = pulse
        self.initialErrorContext = initialErrorContext
        self.onDismiss = onDismiss
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(initialErrorContext == nil ? "Send Feedback" : "Report Error")
                .font(.headline)

            if didSend {
                confirmationView
            } else {
                formView
            }
        }
        .padding(20)
        .frame(width: 420)
    }

    private var formView: some View {
        VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text("Message")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)

                ZStack(alignment: .topLeading) {
                    TextEditor(text: $message)
                        .font(.body)
                        .scrollContentBackground(.hidden)
                        .padding(6)
                        .frame(height: 110)
                        .background(
                            RoundedRectangle(cornerRadius: 6)
                                .fill(Color(nsColor: .textBackgroundColor))
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 6)
                                .stroke(Color(nsColor: .separatorColor), lineWidth: 1)
                        )

                    if message.isEmpty {
                        Text(initialErrorContext == nil
                             ? "Share a bug, suggestion, or question..."
                             : "Describe what you were doing when this happened...")
                            .foregroundStyle(.tertiary)
                            .padding(.horizontal, 11)
                            .padding(.vertical, 10)
                            .allowsHitTesting(false)
                    }
                }
            }

            TextField("Email (optional, for reply)", text: $email)
                .textFieldStyle(.roundedBorder)

            Toggle("Include app version, macOS version, and recent diagnostics", isOn: $includeDiagnostics)
                .toggleStyle(.checkbox)

            DisclosureGroup("View data to be sent", isExpanded: $showDataPreview) {
                ScrollView {
                    Text(previewJSON)
                        .font(.system(.caption, design: .monospaced))
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(8)
                }
                .frame(maxHeight: 150)
                .background(
                    RoundedRectangle(cornerRadius: 6)
                        .fill(Color(nsColor: .textBackgroundColor))
                )
                .overlay(
                    RoundedRectangle(cornerRadius: 6)
                        .stroke(Color(nsColor: .separatorColor), lineWidth: 1)
                )
                .padding(.top, 4)
            }
            .font(.subheadline)

            if let errorMessage {
                Text(errorMessage)
                    .font(.caption)
                    .foregroundStyle(.red)
            }

            HStack {
                Spacer()
                Button("Cancel") {
                    closeSheet()
                }
                .keyboardShortcut(.cancelAction)
                .disabled(isSending)

                Button {
                    submitFeedback()
                } label: {
                    if isSending {
                        ProgressView()
                            .controlSize(.small)
                            .frame(width: 44)
                    } else {
                        Text("Send")
                    }
                }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
                .disabled(isSending || message.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
            .padding(.top, 4)
        }
    }

    private var confirmationView: some View {
        VStack(alignment: .leading, spacing: 12) {
            Label("Feedback sent. Thank you!", systemImage: "checkmark.circle.fill")
                .foregroundStyle(.green)

            HStack {
                Spacer()
                Button("Done") {
                    closeSheet()
                }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
            }
        }
    }

    private var previewJSON: String {
        pulse.previewFeedbackJSON(
            message: message,
            email: email,
            includeDiagnostics: includeDiagnostics,
            errorContext: initialErrorContext
        )
    }

    private func submitFeedback() {
        errorMessage = nil
        isSending = true
        let currentMessage = message
        let currentEmail = email
        let currentIncludeDiagnostics = includeDiagnostics
        let currentContext = initialErrorContext

        Task {
            do {
                try await pulse.sendFeedback(
                    message: currentMessage,
                    email: currentEmail,
                    includeDiagnostics: currentIncludeDiagnostics,
                    errorContext: currentContext
                )
                isSending = false
                didSend = true
            } catch {
                isSending = false
                errorMessage = error.localizedDescription
            }
        }
    }

    private func closeSheet() {
        if let onDismiss {
            onDismiss()
        } else {
            dismiss()
        }
    }
}

public struct AppPulseTelemetryToggle: View {
    private let pulse: AppPulse
    @State private var isEnabled: Bool

    public init(pulse: AppPulse) {
        self.pulse = pulse
        self._isEnabled = State(initialValue: pulse.isTelemetryEnabled)
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Toggle("Share anonymous usage and error data", isOn: $isEnabled)
                .onChange(of: isEnabled) { _, newValue in
                    pulse.isTelemetryEnabled = newValue
                }

            Text("Sends app version, macOS version, install week, feature counts, and redacted errors using a daily rotating ID. Nothing leaves your Mac while off.")
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
    }
}

public struct AppPulseErrorReportButton: View {
    private let pulse: AppPulse
    private let title: String
    private let errorContext: String
    @State private var isPresentingSheet: Bool = false

    public init(
        pulse: AppPulse,
        title: String = "Report Error",
        errorContext: String
    ) {
        self.pulse = pulse
        self.title = title
        self.errorContext = errorContext
    }

    public var body: some View {
        Button(title) {
            isPresentingSheet = true
        }
        .controlSize(.small)
        .sheet(isPresented: $isPresentingSheet) {
            AppPulseFeedbackSheet(
                pulse: pulse,
                initialErrorContext: errorContext
            ) {
                isPresentingSheet = false
            }
        }
    }
}

#endif
