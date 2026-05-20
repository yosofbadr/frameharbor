import CoreServices
import Foundation

/// Reports changes below a folder, which does not have to exist yet.
final class FolderWatcher {
    private let stream: FSEventStreamRef
    private let continuation: AsyncStream<Void>.Continuation
    let changes: AsyncStream<Void>

    init?(_ folder: URL) {
        let (changes, continuation) = AsyncStream.makeStream(of: Void.self, bufferingPolicy: .bufferingNewest(1))
        let box = Unmanaged.passRetained(ContinuationBox(continuation))
        var context = FSEventStreamContext(
            version: 0, info: box.toOpaque(), retain: nil,
            release: { Unmanaged<ContinuationBox>.fromOpaque($0!).release() }, copyDescription: nil)
        let stream = FSEventStreamCreate(
            nil,
            { _, info, _, _, _, _ in
                Unmanaged<ContinuationBox>.fromOpaque(info!).takeUnretainedValue().continuation.yield()
            },
            &context, [folder.path] as CFArray, FSEventStreamEventId(kFSEventStreamEventIdSinceNow), 0.4,
            FSEventStreamCreateFlags(kFSEventStreamCreateFlagWatchRoot))
        guard let stream else {
            box.release()
            return nil
        }
        FSEventStreamSetDispatchQueue(stream, .global(qos: .utility))
        FSEventStreamStart(stream)
        self.stream = stream
        self.changes = changes
        self.continuation = continuation
    }

    deinit {
        FSEventStreamStop(stream)
        FSEventStreamInvalidate(stream)
        FSEventStreamRelease(stream)
        continuation.finish()
    }

    private final class ContinuationBox {
        let continuation: AsyncStream<Void>.Continuation
        init(_ continuation: AsyncStream<Void>.Continuation) { self.continuation = continuation }
    }
}
