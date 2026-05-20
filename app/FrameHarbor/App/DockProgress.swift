import AppKit

/// Draws a progress bar over the Dock icon while an ingest is running.
@MainActor
final class DockProgress {
    private let indicator = NSProgressIndicator()
    private lazy var tile: NSView = {
        let size = NSApp.dockTile.size
        let icon = NSImageView(frame: NSRect(origin: .zero, size: size))
        icon.image = NSApp.applicationIconImage
        icon.imageScaling = .scaleProportionallyUpOrDown
        indicator.isIndeterminate = false
        indicator.minValue = 0
        indicator.maxValue = 1
        indicator.frame = NSRect(x: size.width * 0.12, y: size.height * 0.1, width: size.width * 0.76, height: 20)
        icon.addSubview(indicator)
        return icon
    }()

    func show(_ fraction: Double?) {
        let dock = NSApp.dockTile
        if let fraction {
            dock.contentView = tile
            indicator.doubleValue = fraction
        } else {
            dock.contentView = nil
        }
        dock.display()
    }
}
