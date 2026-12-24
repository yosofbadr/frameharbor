import SwiftUI

/// An `NSCollectionView`, because it recycles its cells, moves the selection
/// with the arrow keys and stays smooth with ten thousand items.
struct MediaGrid: NSViewRepresentable {
    let root: String
    let days: [MediaDay]
    let tileWidth: Double
    let statuses: [String: FileStatus]
    /// Room kept free under the last row for whatever floats over the grid.
    var bottomInset = 0.0
    @Binding var preview: URL?
    /// Called with the factor of a pinch.
    var zoom: (Double) -> Void = { _ in }

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> NSScrollView {
        let collection = GridCollectionView()
        // Setting the first layout discards classes registered before it.
        collection.collectionViewLayout = context.coordinator.makeLayout()
        collection.dataSource = context.coordinator
        collection.delegate = context.coordinator
        collection.isSelectable = true
        collection.backgroundColors = [.clear]
        collection.register(MediaCell.self, forItemWithIdentifier: MediaCell.identifier)
        collection.register(
            DayHeader.self, forSupplementaryViewOfKind: NSCollectionView.elementKindSectionHeader,
            withIdentifier: DayHeader.identifier)
        collection.setDraggingSourceOperationMask(.copy, forLocal: false)
        collection.setAccessibilityLabel("Files")
        collection.onPreview = { [coordinator = context.coordinator] in coordinator.togglePreview() }
        collection.onZoom = { [coordinator = context.coordinator] in coordinator.zoom(by: $0) }
        collection.menu = context.coordinator.makeMenu()
        context.coordinator.collection = collection

        let scroll = NSScrollView()
        scroll.documentView = collection
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        scroll.automaticallyAdjustsContentInsets = false
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        if scroll.contentInsets.bottom != bottomInset { scroll.contentInsets.bottom = bottomInset }
        context.coordinator.update(to: self)
    }

    fileprivate static let headerHeight = 40.0

    /// As many columns as fit at the tile width. The tiles then share the row,
    /// and every one keeps the same shape.
    fileprivate static func section(
        _ tileWidth: Double, in environment: any NSCollectionLayoutEnvironment
    ) -> NSCollectionLayoutSection {
        let spacing = 12.0
        let inset = 20.0
        let width = environment.container.effectiveContentSize.width - inset * 2
        let columns = max(1, Int((width + spacing) / (tileWidth + spacing)))
        let itemWidth = (width - spacing * Double(columns - 1)) / Double(columns)
        let item = NSCollectionLayoutItem(
            layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .fractionalHeight(1)))
        let group = NSCollectionLayoutGroup.horizontal(
            layoutSize: .init(
                widthDimension: .fractionalWidth(1),
                heightDimension: .absolute(MediaCellView.height(forWidth: itemWidth))),
            subitem: item, count: columns)
        group.interItemSpacing = .fixed(spacing)
        let section = NSCollectionLayoutSection(group: group)
        section.interGroupSpacing = spacing
        section.contentInsets = .init(top: 6, leading: inset, bottom: 24, trailing: inset)
        let header = NSCollectionLayoutBoundarySupplementaryItem(
            layoutSize: .init(widthDimension: .fractionalWidth(1), heightDimension: .absolute(headerHeight)),
            elementKind: NSCollectionView.elementKindSectionHeader, alignment: .top)
        header.pinToVisibleBounds = true
        section.boundarySupplementaryItems = [header]
        section.supplementariesFollowContentInsets = false
        return section
    }
}

/// A collection view that answers the keyboard the way Finder does: Space opens
/// Quick Look, and an arrow key starts at the first item on screen. It also
/// tells the tile under the pointer to show its caption.
final class GridCollectionView: NSCollectionView {
    var onPreview: () -> Void = {}
    var onZoom: (Double) -> Void = { _ in }
    private weak var hovered: MediaCellView?
    private var hoverArea: NSTrackingArea?

    override func keyDown(with event: NSEvent) {
        if event.charactersIgnoringModifiers == " " {
            onPreview()
        } else if event.specialKey?.isArrow == true, selectionIndexPaths.isEmpty,
            let first = indexPathsForVisibleItems().min() {
            selectionIndexPaths = [first]
        } else {
            super.keyDown(with: event)
        }
    }

    override func magnify(with event: NSEvent) {
        onZoom(1 + event.magnification)
    }

    override func mouseDown(with event: NSEvent) {
        super.mouseDown(with: event)
        if event.clickCount == 2, !selectionIndexPaths.isEmpty { onPreview() }
    }

    override func layout() {
        super.layout()
        removeAbandonedCells()
        hoverUnderPointer()
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        NotificationCenter.default.removeObserver(self, name: NSView.boundsDidChangeNotification, object: nil)
        guard window != nil else { return }
        if hoverArea == nil {
            let area = NSTrackingArea(
                rect: .zero, options: [.mouseEnteredAndExited, .mouseMoved, .activeInActiveApp, .inVisibleRect],
                owner: self)
            addTrackingArea(area)
            hoverArea = area
        }
        // Scrolling moves the tiles under a pointer that stays still.
        guard let clip = enclosingScrollView?.contentView else { return }
        clip.postsBoundsChangedNotifications = true
        NotificationCenter.default.addObserver(
            self, selector: #selector(hoverUnderPointer), name: NSView.boundsDidChangeNotification, object: clip)
    }

    override func mouseEntered(with event: NSEvent) {
        hover(at: convert(event.locationInWindow, from: nil))
    }

    override func mouseMoved(with event: NSEvent) {
        hover(at: convert(event.locationInWindow, from: nil))
    }

    override func mouseExited(with event: NSEvent) {
        hover(at: nil)
    }

    @objc private func hoverUnderPointer() {
        guard let window, NSApp.isActive else { return hover(at: nil) }
        hover(at: convert(window.mouseLocationOutsideOfEventStream, from: nil))
    }

    private func hover(at point: NSPoint?) {
        var tile: MediaCellView?
        // The day's header is pinned over the top of the grid.
        let clear = visibleRect.divided(atDistance: MediaGrid.headerHeight, from: .minYEdge).remainder
        if let point, clear.contains(point), let path = indexPathForItem(at: point) {
            tile = item(at: path)?.view as? MediaCellView
        }
        if hovered !== tile { hovered?.setHovered(false) }
        tile?.setHovered(true)
        hovered = tile
    }

    /// While its size changes, a collection view can ask for cells and then drop
    /// them without recycling them. They would stay on screen under the others.
    private func removeAbandonedCells() {
        let current = Set(visibleItems().map { ObjectIdentifier($0.view) })
        for case let view as MediaCellView in subviews
        where !view.isHidden && !current.contains(ObjectIdentifier(view)) {
            view.removeFromSuperview()
        }
    }

    /// A right click acts on the item under the pointer, selected or not.
    override func menu(for event: NSEvent) -> NSMenu? {
        guard let path = indexPathForItem(at: convert(event.locationInWindow, from: nil)) else { return nil }
        if !selectionIndexPaths.contains(path) { selectionIndexPaths = [path] }
        return super.menu(for: event)
    }
}

extension NSEvent.SpecialKey {
    fileprivate var isArrow: Bool { [.upArrow, .downArrow, .leftArrow, .rightArrow].contains(self) }
}

extension MediaGrid {
    @MainActor
    final class Coordinator: NSObject, NSCollectionViewDataSource, NSCollectionViewDelegate {
        weak var collection: GridCollectionView?
        private var grid: MediaGrid
        private var hasLoaded = false
        /// The item kept at the top while the size changes, and where that put
        /// the scroll position. It holds until the user scrolls.
        private var anchor: (item: IndexPath, offset: CGFloat)?

        init(_ grid: MediaGrid) { self.grid = grid }

        func update(to grid: MediaGrid) {
            let previous = self.grid
            self.grid = grid
            guard let collection else { return }
            if !hasLoaded || previous.days != grid.days {
                hasLoaded = true
                collection.reloadData()
                return
            }
            if previous.tileWidth != grid.tileWidth {
                resizeItems(in: collection)
            }
            for case let cell as MediaCell in collection.visibleItems() {
                cell.update(status: cell.media?.status(in: grid.statuses), tileWidth: grid.tileWidth)
            }
        }

        /// One layout for the life of the grid: replacing it leaves cells of the
        /// old one behind when the size changes quickly.
        func makeLayout() -> NSCollectionViewLayout {
            NSCollectionViewCompositionalLayout { [weak self] _, environment in
                MainActor.assumeIsolated {
                    self.map { MediaGrid.section($0.grid.tileWidth, in: environment) }
                }
            }
        }

        private func resizeItems(in collection: NSCollectionView) {
            guard let layout = collection.collectionViewLayout, let clip = collection.enclosingScrollView?.contentView
            else { return }
            let offset = clip.bounds.minY
            let top = anchor.flatMap { $0.offset == offset ? $0.item : nil }
                ?? collection.indexPathsForVisibleItems().filter {
                    (layout.layoutAttributesForItem(at: $0)?.frame.maxY ?? 0) > offset + MediaGrid.headerHeight
                }.min()
            layout.invalidateLayout()
            collection.layoutSubtreeIfNeeded()
            guard offset > 0, let top, let frame = layout.layoutAttributesForItem(at: top)?.frame else { return }
            let limit = max(0, collection.frame.height - clip.bounds.height)
            clip.scroll(to: NSPoint(x: 0, y: min(max(0, frame.minY - MediaGrid.headerHeight), limit)))
            collection.enclosingScrollView?.reflectScrolledClipView(clip)
            anchor = (top, clip.bounds.minY)
        }

        private func item(at path: IndexPath) -> MediaItem { grid.days[path.section].items[path.item] }

        private func url(of item: MediaItem) -> URL { URL(filePath: grid.root + "/" + item.path) }

        private var selected: MediaItem? { collection?.selectionIndexPaths.first.map(item) }

        func zoom(by factor: Double) { grid.zoom(factor) }

        func togglePreview() {
            grid.preview = grid.preview == nil ? selected.map(url) : nil
        }

        func makeMenu() -> NSMenu {
            let menu = NSMenu()
            let preview = menu.addItem(withTitle: "Quick Look", action: #selector(previewSelection), keyEquivalent: "")
            preview.image = NSImage(systemSymbolName: "eye", accessibilityDescription: nil)
            let reveal = menu.addItem(withTitle: "Show in Finder", action: #selector(revealSelection), keyEquivalent: "")
            reveal.image = NSImage(systemSymbolName: "folder", accessibilityDescription: nil)
            for item in menu.items { item.target = self }
            return menu
        }

        @objc private func previewSelection() { grid.preview = selected.map(url) }

        @objc private func revealSelection() {
            if let selected { Finder.reveal(url(of: selected)) }
        }

        func numberOfSections(in collectionView: NSCollectionView) -> Int { grid.days.count }

        func collectionView(_ collectionView: NSCollectionView, numberOfItemsInSection section: Int) -> Int {
            grid.days[section].items.count
        }

        func collectionView(
            _ collectionView: NSCollectionView, itemForRepresentedObjectAt indexPath: IndexPath
        ) -> NSCollectionViewItem {
            let cell = collectionView.makeItem(withIdentifier: MediaCell.identifier, for: indexPath)
            if let cell = cell as? MediaCell {
                let media = item(at: indexPath)
                cell.show(
                    media, root: grid.root, status: media.status(in: grid.statuses), tileWidth: grid.tileWidth)
            }
            return cell
        }

        func collectionView(
            _ collectionView: NSCollectionView, viewForSupplementaryElementOfKind kind: String, at indexPath: IndexPath
        ) -> NSView {
            let view = collectionView.makeSupplementaryView(
                ofKind: kind, withIdentifier: DayHeader.identifier, for: indexPath)
            (view as? DayHeader)?.show(grid.days[indexPath.section])
            return view
        }

        func collectionView(
            _ collectionView: NSCollectionView, didEndDisplaying item: NSCollectionViewItem,
            forRepresentedObjectAt indexPath: IndexPath
        ) {
            (item as? MediaCell)?.cancelLoading()
        }

        func collectionView(
            _ collectionView: NSCollectionView, pasteboardWriterForItemAt indexPath: IndexPath
        ) -> (any NSPasteboardWriting)? {
            url(of: item(at: indexPath)) as NSURL
        }
    }
}
