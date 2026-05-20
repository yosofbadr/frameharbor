import AppKit

final class MediaCell: NSCollectionViewItem {
    static let identifier = NSUserInterfaceItemIdentifier("MediaCell")
    static let labelHeight = 24.0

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

    func show(_ media: MediaItem, root: String, status: FileStatus?, size: Double) {
        self.media = media
        self.root = root
        pixels = pixels(for: size)
        cellView.show(media)
        cellView.status = status
        load()
    }

    func update(status: FileStatus?, size: Double) {
        cellView.status = status
        let needed = pixels(for: size)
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

    /// Two sizes cover the whole range of the slider, so dragging it does not
    /// ask QuickLook for a new image at every step.
    private func pixels(for size: Double) -> Int {
        Int((size <= 150 ? 150 : 240) * (view.window?.backingScaleFactor ?? 2))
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

/// Draws a thumbnail the way Finder's icon view does: the image, its name, and
/// a selection that covers both.
final class MediaCellView: NSView {
    private let plate = CALayer()
    private let picture = CALayer()
    private let placeholder = NSImageView()
    private let label = NSTextField(labelWithString: "")
    private let labelPlate = CALayer()
    private let caption = BadgeLabel()
    private let statusBadge = NSImageView()
    private var kind = MediaKind.photo

    var image: CGImage? {
        didSet {
            guard image !== oldValue else { return }
            picture.contents = image
            placeholder.isHidden = image != nil
            needsLayout = true
        }
    }

    var duration: Duration? {
        didSet {
            guard kind == .video else { return }
            caption.symbolName = "video.fill"
            caption.text = duration.map { $0.formatted(.time(pattern: .minuteSecond)) } ?? ""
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
        plate.cornerRadius = 8
        plate.cornerCurve = .continuous
        picture.cornerRadius = 3
        picture.masksToBounds = true
        picture.contentsGravity = .resizeAspect
        labelPlate.cornerRadius = 5
        labelPlate.cornerCurve = .continuous
        for part in [plate, picture, labelPlate] {
            part.actions = ["position": NSNull(), "bounds": NSNull(), "contents": NSNull(), "backgroundColor": NSNull()]
            layer?.addSublayer(part)
        }
        label.font = .preferredFont(forTextStyle: .subheadline)
        label.alignment = .center
        label.lineBreakMode = .byTruncatingMiddle
        placeholder.symbolConfiguration = .init(textStyle: .title1)
        placeholder.contentTintColor = .tertiaryLabelColor
        for subview in [placeholder, label, caption, statusBadge] { addSubview(subview) }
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
        label.stringValue = media.name
        caption.symbolName = media.kind == .video ? "video.fill" : nil
        caption.text = media.isRawPair ? "RAW+J" : media.kind == .raw ? "RAW" : ""
        toolTip = "\(media.name)\n\(media.captured.formatted(date: .abbreviated, time: .shortened))"
        updateAccessibility()
        needsLayout = true
    }

    override func updateLayer() {
        let isActive = window?.isKeyWindow == true && window?.firstResponder is NSCollectionView
        plate.backgroundColor = isSelected ? NSColor.quaternarySystemFill.cgColor : nil
        labelPlate.backgroundColor = isSelected
            ? (isActive ? NSColor.selectedContentBackgroundColor : .unemphasizedSelectedContentBackgroundColor).cgColor
            : nil
        label.textColor = isSelected && isActive ? .alternateSelectedControlTextColor : .labelColor
    }

    override func layout() {
        super.layout()
        let area = NSRect(x: 0, y: 0, width: bounds.width, height: bounds.height - MediaCell.labelHeight)
        let inner = area.insetBy(dx: 6, dy: 6)
        plate.frame = area
        picture.contentsScale = window?.backingScaleFactor ?? 2
        let shown = image.map { inner.fitting(CGSize(width: $0.width, height: $0.height)) }
            ?? inner.fitting(CGSize(width: 3, height: 2))
        picture.frame = shown
        placeholder.frame = shown

        let labelWidth = min(label.intrinsicContentSize.width + 10, bounds.width)
        label.frame = NSRect(x: 2, y: area.maxY + 4, width: bounds.width - 4, height: 16)
        labelPlate.frame = NSRect(
            x: (bounds.width - labelWidth) / 2, y: area.maxY + 3, width: labelWidth, height: 18)

        let captionSize = caption.fittingSize
        caption.frame = NSRect(
            x: min(shown.minX + 5, shown.midX - captionSize.width / 2), y: shown.maxY - captionSize.height - 5,
            width: captionSize.width, height: captionSize.height)
        statusBadge.frame = NSRect(x: shown.maxX - 23, y: shown.minY + 5, width: 18, height: 18)
    }

    override func accessibilityPerformPress() -> Bool {
        onPress()
        return true
    }

    private func updateAccessibility() {
        setAccessibilityLabel([label.stringValue, status?.label].compactMap(\.self).joined(separator: ", "))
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

extension NSRect {
    /// The largest centred rectangle with the proportions of `size`.
    fileprivate func fitting(_ size: CGSize) -> NSRect {
        let scale = min(width / size.width, height / size.height)
        let fitted = CGSize(width: (size.width * scale).rounded(), height: (size.height * scale).rounded())
        return NSRect(
            x: (midX - fitted.width / 2).rounded(), y: (midY - fitted.height / 2).rounded(),
            width: fitted.width, height: fitted.height)
    }
}
