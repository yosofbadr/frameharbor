import AppKit

final class MediaCell: NSCollectionViewItem {
    static let identifier = NSUserInterfaceItemIdentifier("MediaCell")

    private(set) var media: MediaItem?
    private var root = ""
    private var pixels = 0
    private var loading: Task<Void, Never>?

    private var cellView: MediaCellView { view as! MediaCellView }

    override func loadView() {
        let view = MediaCellView()
        view.onPress = { [weak self] in self?.select() }
        self.view = view
    }

    override var isSelected: Bool {
        didSet { cellView.isSelected = isSelected }
    }

    override var highlightState: NSCollectionViewItem.HighlightState {
        didSet { cellView.isSelected = isSelected || highlightState == .forSelection }
    }

    func show(_ media: MediaItem, root: String, status: FileStatus?, tileWidth: Double) {
        self.media = media
        self.root = root
        pixels = pixels(for: tileWidth)
        cellView.show(media)
        cellView.status = status
        load()
    }

    func update(status: FileStatus?, tileWidth: Double) {
        cellView.status = status
        let needed = pixels(for: tileWidth)
        if needed != pixels {
            pixels = needed
            load()
        }
    }

    func cancelLoading() {
        loading?.cancel()
        loading = nil
    }

    override func prepareForReuse() {
        super.prepareForReuse()
        cancelLoading()
        media = nil
    }

    private func select() {
        guard let collectionView, let path = collectionView.indexPath(for: self) else { return }
        collectionView.selectionIndexPaths = [path]
        collectionView.window?.makeFirstResponder(collectionView)
    }

    /// Two sizes cover the whole range of tile widths, so zooming does not ask
    /// QuickLook for a new image at every step. A tile can grow to almost twice
    /// its narrowest width before another column fits.
    private func pixels(for tileWidth: Double) -> Int {
        Int((tileWidth <= 200 ? 320 : 640) * (view.window?.backingScaleFactor ?? 2))
    }

    private func load() {
        cancelLoading()
        guard let media, media.kind != .audio else { return }
        let key = ThumbnailStore.Key(
            path: root + "/" + media.path, bytes: media.bytes, modified: media.captured, pixels: pixels)
        let store = ThumbnailStore.shared
        if let image = store.cachedImage(for: key) { cellView.image = image }
        cellView.duration = store.cachedDuration(for: key)
        let needsDuration = media.kind == .video && cellView.duration == nil
        guard store.cachedImage(for: key) == nil || needsDuration else { return }
        loading = Task { [weak self] in
            if let image = await store.image(for: key), !Task.isCancelled { self?.cellView.image = image }
            guard needsDuration, !Task.isCancelled else { return }
            if let duration = await store.duration(for: key), !Task.isCancelled { self?.cellView.duration = duration }
        }
    }
}

/// A tile: the picture cropped to one shape. The name and a line about the
/// file show over it while the pointer is there. A ring marks the selection.
final class MediaCellView: NSView {
    /// Width over height of every picture, the shape of a camera's frame.
    private static let aspect = 1.5

    static func height(forWidth width: Double) -> Double {
        (width / aspect).rounded()
    }

    private let picture = CALayer()
    private let ring = CALayer()
    private let placeholder = NSImageView()
    private let caption = CaptionOverlay()
    private let badge = BadgeLabel()
    private let statusBadge = NSImageView()
    private var kind = MediaKind.photo
    private var isHovered = false

    var image: CGImage? {
        didSet {
            guard image !== oldValue else { return }
            picture.contents = image
            placeholder.isHidden = image != nil
        }
    }

    var duration: Duration? {
        didSet {
            guard kind == .video else { return }
            badge.text = duration.map { $0.formatted(.time(pattern: .minuteSecond)) } ?? ""
            needsLayout = true
        }
    }

    var status: FileStatus? {
        didSet {
            guard status != oldValue else { return }
            statusBadge.image = status?.badge
            statusBadge.toolTip = status?.label
            updateAccessibility()
        }
    }

    var isSelected = false {
        didSet {
            guard isSelected != oldValue else { return }
            needsDisplay = true
            setAccessibilitySelected(isSelected)
        }
    }

    /// How VoiceOver selects an item.
    var onPress: () -> Void = {}

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        picture.cornerRadius = 10
        picture.cornerCurve = .continuous
        picture.masksToBounds = true
        picture.contentsGravity = .resizeAspectFill
        picture.borderWidth = 1
        ring.cornerRadius = 14.5
        ring.cornerCurve = .continuous
        ring.borderWidth = 3
        for part in [picture, ring] {
            part.actions = [
                "position": NSNull(), "bounds": NSNull(), "contents": NSNull(), "backgroundColor": NSNull(),
                "borderColor": NSNull(), "hidden": NSNull(),
            ]
            layer?.addSublayer(part)
        }
        caption.alphaValue = 0
        placeholder.symbolConfiguration = .init(textStyle: .title1)
        placeholder.contentTintColor = .tertiaryLabelColor
        for subview in [placeholder, caption, badge, statusBadge] { addSubview(subview) }
        setAccessibilityElement(true)
        setAccessibilityRole(.image)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override var isFlipped: Bool { true }
    override var wantsUpdateLayer: Bool { true }

    func show(_ media: MediaItem) {
        kind = media.kind
        image = nil
        placeholder.isHidden = false
        placeholder.image = NSImage(systemSymbolName: media.kind.symbolName, accessibilityDescription: nil)
        caption.name.stringValue = media.name
        caption.detail.stringValue = media.detail
        badge.symbolName = media.kind == .video ? "video.fill" : nil
        badge.text = ""
        setHovered(false, animated: false)
        updateAccessibility()
        needsLayout = true
    }

    func setHovered(_ hovered: Bool, animated: Bool = true) {
        guard hovered != isHovered else { return }
        isHovered = hovered
        NSAnimationContext.runAnimationGroup { context in
            context.duration = animated ? 0.12 : 0
            caption.animator().alphaValue = hovered ? 1 : 0
        }
    }

    override func updateLayer() {
        let isActive = window?.isKeyWindow == true && window?.firstResponder is NSCollectionView
        picture.backgroundColor = NSColor.quaternarySystemFill.cgColor
        picture.borderColor = NSColor.separatorColor.cgColor
        ring.isHidden = !isSelected
        ring.borderColor = (isActive ? NSColor.controlAccentColor : .tertiaryLabelColor).cgColor
    }

    override func layout() {
        super.layout()
        let frame = bounds
        picture.contentsScale = window?.backingScaleFactor ?? 2
        picture.frame = frame
        // The ring stands clear of the picture, as a selection does in Photos.
        ring.frame = frame.insetBy(dx: -5.5, dy: -5.5)
        placeholder.frame = frame

        let captionHeight = min(CaptionOverlay.height, frame.height)
        caption.frame = NSRect(x: 0, y: frame.maxY - captionHeight, width: frame.width, height: captionHeight)
        badge.frame = NSRect(origin: NSPoint(x: 8, y: 8), size: badge.fittingSize)
        statusBadge.frame = NSRect(x: frame.maxX - 26, y: 8, width: 18, height: 18)
    }

    override func accessibilityPerformPress() -> Bool {
        onPress()
        return true
    }

    private func updateAccessibility() {
        setAccessibilityLabel(
            [caption.name.stringValue, caption.detail.stringValue, status?.label]
                .compactMap(\.self).joined(separator: ", "))
    }
}

/// The name and a line about the file, on a shade that keeps them legible over
/// any picture.
private final class CaptionOverlay: NSView {
    static let height = 64.0

    let name = NSTextField(labelWithString: "")
    let detail = NSTextField(labelWithString: "")

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        // The tile's own corners, so the shade does not square them off.
        layer?.cornerRadius = 10
        layer?.cornerCurve = .continuous
        layer?.maskedCorners = [.layerMinXMaxYCorner, .layerMaxXMaxYCorner]
        name.font = .systemFont(ofSize: NSFont.systemFontSize, weight: .medium)
        name.textColor = .white
        name.lineBreakMode = .byTruncatingMiddle
        detail.font = .preferredFont(forTextStyle: .callout)
        detail.textColor = NSColor.white.withAlphaComponent(0.8)
        detail.lineBreakMode = .byTruncatingTail
        for label in [name, detail] { addSubview(label) }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override var isFlipped: Bool { true }

    override func makeBackingLayer() -> CALayer {
        let shade = CAGradientLayer()
        shade.colors = [0, 0.45, 0.7].map { NSColor.black.withAlphaComponent($0).cgColor }
        return shade
    }

    override func layout() {
        super.layout()
        name.frame = NSRect(x: 10, y: bounds.maxY - 43, width: bounds.width - 20, height: 17)
        detail.frame = NSRect(x: 10, y: bounds.maxY - 25, width: bounds.width - 20, height: 16)
    }
}

/// Small text on a dark plate, legible over any picture.
private final class BadgeLabel: NSView {
    private let symbol = NSImageView()
    private let label = NSTextField(labelWithString: "")
    private let stack: NSStackView

    var text = "" { didSet { refresh() } }

    var symbolName: String? {
        didSet {
            guard symbolName != oldValue else { return }
            symbol.image = symbolName.flatMap { NSImage(systemSymbolName: $0, accessibilityDescription: nil) }
            refresh()
        }
    }

    init() {
        stack = NSStackView(views: [symbol, label])
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = 4
        layer?.cornerCurve = .continuous
        layer?.backgroundColor = NSColor.black.withAlphaComponent(0.55).cgColor
        label.font = .monospacedDigitSystemFont(ofSize: 10, weight: .semibold)
        label.textColor = .white
        symbol.contentTintColor = .white
        symbol.symbolConfiguration = .init(pointSize: 9, weight: .semibold)
        stack.spacing = 3
        stack.edgeInsets = NSEdgeInsets(top: 2, left: 5, bottom: 2, right: 5)
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor),
            stack.topAnchor.constraint(equalTo: topAnchor),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
        refresh()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override var fittingSize: NSSize { stack.fittingSize }

    private func refresh() {
        label.stringValue = text
        label.isHidden = text.isEmpty
        symbol.isHidden = symbolName == nil
        isHidden = text.isEmpty && symbolName == nil
    }
}

final class DayHeader: NSVisualEffectView, NSCollectionViewElement {
    static let identifier = NSUserInterfaceItemIdentifier("DayHeader")
    private let title = NSTextField(labelWithString: "")
    private let count = NSTextField(labelWithString: "")

    override init(frame: NSRect) {
        super.init(frame: frame)
        material = .contentBackground
        blendingMode = .withinWindow
        title.font = .preferredFont(forTextStyle: .headline)
        count.font = .preferredFont(forTextStyle: .callout)
        count.textColor = .secondaryLabelColor
        let stack = NSStackView(views: [title, count])
        stack.alignment = .firstBaseline
        stack.distribution = .equalSpacing
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 20),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -20),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func show(_ day: MediaDay) {
        title.stringValue = day.date.formatted(.dateTime.weekday(.wide).day().month(.wide).year())
        count.stringValue = day.items.count.counted("item")
    }
}

extension MediaKind {
    var symbolName: String {
        switch self {
        case .raw, .photo: "photo"
        case .video: "video"
        case .audio: "waveform"
        case .sidecar, .other: "doc"
        }
    }
}

extension FileStatus {
    var label: String {
        switch self {
        case .verified: "Verified"
        case .existing: "Already there"
        case .failed: "Failed"
        }
    }

    @MainActor
    fileprivate var badge: NSImage? {
        let (name, color): (String, NSColor) =
            switch self {
            case .verified: ("checkmark.circle.fill", .systemGreen)
            case .existing: ("checkmark.circle.fill", .systemGray)
            case .failed: ("exclamationmark.circle.fill", .systemRed)
            }
        return NSImage(systemSymbolName: name, accessibilityDescription: label)?
            .withSymbolConfiguration(
                .init(pointSize: 15, weight: .semibold).applying(.init(paletteColors: [.white, color])))
    }
}
