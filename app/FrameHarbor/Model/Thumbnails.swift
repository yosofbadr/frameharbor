import AVFoundation
import AppKit
import QuickLookThumbnailing

/// Loads and caches thumbnails for the grid. Requests are cheap to abandon:
/// cancelling the task cancels the QuickLook request behind it.
@MainActor
final class ThumbnailStore {
    static let shared = ThumbnailStore()

    struct Key: Hashable, Sendable {
        var path: String
        var bytes: Int64
        var modified: Date
        /// Longest side in pixels.
        var pixels: Int
    }

    private final class Box<Value> {
        let value: Value
        init(_ value: Value) { self.value = value }
    }

    private let images = NSCache<NSString, CGImage>()
    private let durations = NSCache<NSString, Box<Duration>>()

    private init() {
        images.totalCostLimit = 320 << 20
        durations.countLimit = 20_000
    }

    func cachedImage(for key: Key) -> CGImage? {
        images.object(forKey: key.cacheKey)
    }

    func image(for key: Key) async -> CGImage? {
        if let cached = cachedImage(for: key) { return cached }
        guard let image = await Self.generate(key) else { return nil }
        images.setObject(image, forKey: key.cacheKey, cost: image.bytesPerRow * image.height)
        return image
    }

    func cachedDuration(for key: Key) -> Duration? {
        durations.object(forKey: key.cacheKey)?.value
    }

    func duration(for key: Key) async -> Duration? {
        if let cached = cachedDuration(for: key) { return cached }
        let asset = AVURLAsset(url: URL(filePath: key.path))
        guard let time = try? await asset.load(.duration), time.isNumeric else { return nil }
        let duration = Duration.seconds(time.seconds)
        durations.setObject(Box(duration), forKey: key.cacheKey)
        return duration
    }

    @concurrent
    private static func generate(_ key: Key) async -> CGImage? {
        // Never changed after this line. The generator is made to be called from any thread.
        nonisolated(unsafe) let request = QLThumbnailGenerator.Request(
            fileAt: URL(filePath: key.path), size: CGSize(width: key.pixels, height: key.pixels),
            scale: 1, representationTypes: .thumbnail)
        let image = await withTaskCancellationHandler {
            await withCheckedContinuation { continuation in
                QLThumbnailGenerator.shared.generateBestRepresentation(for: request) { thumbnail, _ in
                    continuation.resume(returning: thumbnail?.cgImage)
                }
            }
        } onCancel: {
            QLThumbnailGenerator.shared.cancel(request)
        }
        guard !Task.isCancelled else { return nil }
        return image.flatMap(decoded)
    }

    /// Draws the image once so that no decoding is left for the main thread.
    private nonisolated static func decoded(_ image: CGImage) -> CGImage? {
        guard let context = CGContext(
            data: nil, width: image.width, height: image.height, bitsPerComponent: 8, bytesPerRow: 0,
            space: CGColorSpace(name: CGColorSpace.sRGB)!,
            bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)
        else { return image }
        context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        return context.makeImage()
    }
}

extension ThumbnailStore.Key {
    fileprivate var cacheKey: NSString {
        "\(path)|\(bytes)|\(modified.timeIntervalSinceReferenceDate)|\(pixels)" as NSString
    }
}
