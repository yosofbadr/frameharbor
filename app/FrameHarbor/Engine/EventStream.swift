import Foundation
import Synchronization

/// A long-running command: the events it prints, and a way to stop it. The
/// events end by themselves once the command has exited.
///
/// They come in batches, at most ten a second. A card of small files prints
/// thousands of events a second, and a window that redraws for each of them
/// falls far behind the copy.
struct EventStream<Event: Sendable>: Sendable {
    let batches: AsyncThrowingStream<[Event], any Error>
    let interrupt: @Sendable () -> Void

    init(from inbox: EventInbox<Event>, interrupt: @escaping @Sendable () -> Void) {
        batches = AsyncThrowingStream { try await inbox.next() }
        self.interrupt = interrupt
    }
}

/// Collects events from one task until another is ready for them.
final class EventInbox<Event: Sendable>: Sendable {
    private struct Pending {
        var events: [Event] = []
        var error: (any Error)?
        var hasDelivered = false
    }

    private let pending = Mutex(Pending())
    private let arrivals: AsyncStream<Void>
    private let arrival: AsyncStream<Void>.Continuation

    init() {
        (arrivals, arrival) = AsyncStream.makeStream(of: Void.self, bufferingPolicy: .bufferingNewest(1))
    }

    func add(_ events: [Event]) {
        guard !events.isEmpty else { return }
        pending.withLock { $0.events += events }
        arrival.yield()
    }

    func finish(throwing error: (any Error)? = nil) {
        pending.withLock { $0.error = error }
        arrival.finish()
    }

    /// Everything that arrived since the last call, or `nil` at the end.
    func next() async throws -> [Event]? {
        if pending.withLock({ $0.hasDelivered }) { try? await Task.sleep(for: .milliseconds(100)) }
        for await _ in arrivals {
            if let events = take() { return events }
        }
        if let events = take() { return events }
        if let error = pending.withLock({ $0.error }) { throw error }
        return nil
    }

    private func take() -> [Event]? {
        pending.withLock { pending in
            guard !pending.events.isEmpty else { return nil }
            defer { pending.events = [] }
            pending.hasDelivered = true
            return pending.events
        }
    }
}
