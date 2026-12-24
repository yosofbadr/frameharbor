import AppKit
import SwiftUI

/// The files of a report. SwiftUI's `Table` keeps every row it has shown, which
/// takes gigabytes for a full card, so this uses a table that reuses its rows.
struct ReportTable: NSViewRepresentable {
    let rows: [ReportRow]
    @Binding var selection: ReportRow.ID?
    @Binding var order: [KeyPathComparator<ReportRow>]

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> NSScrollView {
        let coordinator = context.coordinator
        let table = NSTableView()
        table.style = .inset
        table.usesAlternatingRowBackgroundColors = true
        table.columnAutoresizingStyle = .lastColumnOnlyAutoresizingStyle
        table.allowsColumnReordering = false
        table.setAccessibilityLabel("Files")
        for column in Column.allCases { table.addTableColumn(column.makeTableColumn()) }
        table.sortDescriptors = [NSSortDescriptor(key: Column.name.rawValue, ascending: true)]
        table.dataSource = coordinator
        table.delegate = coordinator
        table.target = coordinator
        table.doubleAction = #selector(Coordinator.revealClickedRow)
        let menu = NSMenu()
        menu.delegate = coordinator
        table.menu = menu

        let scrollView = NSScrollView()
        scrollView.documentView = table
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.drawsBackground = false
        return scrollView
    }

    func updateNSView(_ scrollView: NSScrollView, context: Context) {
        guard let table = scrollView.documentView as? NSTableView else { return }
        context.coordinator.update(table, to: self)
    }

    enum Column: String, CaseIterable {
        case name, kind, size, status, destination

        var title: String {
            switch self {
            case .name: "Name"
            case .kind: "Kind"
            case .size: "Size"
            case .status: "Status"
            case .destination: "Destination"
            }
        }

        private var widths: (min: CGFloat, ideal: CGFloat, max: CGFloat) {
            switch self {
            case .name: (120, 170, 400)
            case .kind: (50, 60, 90)
            case .size: (60, 70, 100)
            case .status: (100, 120, 400)
            case .destination: (160, 160, .greatestFiniteMagnitude)
            }
        }

        func comparator(_ order: SortOrder) -> KeyPathComparator<ReportRow> {
            switch self {
            case .name: KeyPathComparator(\.name, comparator: .localizedStandard, order: order)
            case .kind: KeyPathComparator(\.kindName, order: order)
            case .size: KeyPathComparator(\.bytes, order: order)
            case .status: KeyPathComparator(\.status, order: order)
            case .destination: KeyPathComparator(\.path, comparator: .localizedStandard, order: order)
            }
        }

        @MainActor
        func makeTableColumn() -> NSTableColumn {
            let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier(rawValue))
            column.title = title
            column.minWidth = widths.min
            column.maxWidth = widths.max
            column.width = widths.ideal
            column.sortDescriptorPrototype = NSSortDescriptor(key: rawValue, ascending: true)
            if self == .size { column.headerCell.alignment = .right }
            return column
        }
    }

    @MainActor
    final class Coordinator: NSObject, NSTableViewDataSource, NSTableViewDelegate, NSMenuDelegate {
        private var parent: ReportTable
        private var rows: [ReportRow] = []
        private var isUpdating = false
        private weak var table: NSTableView?

        init(_ parent: ReportTable) { self.parent = parent }

        func update(_ table: NSTableView, to parent: ReportTable) {
            self.parent = parent
            self.table = table
            isUpdating = true
            defer { isUpdating = false }
            if rows != parent.rows {
                rows = parent.rows
                table.reloadData()
            }
            let selected = parent.selection.flatMap { id in rows.firstIndex { $0.id == id } }
            if let selected, selected != table.selectedRow {
                table.selectRowIndexes([selected], byExtendingSelection: false)
            } else if selected == nil, table.selectedRow >= 0 {
                table.deselectAll(nil)
            }
        }

        func numberOfRows(in tableView: NSTableView) -> Int { rows.count }

        func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
            guard let tableColumn, let column = Column(rawValue: tableColumn.identifier.rawValue) else { return nil }
            let reused = tableView.makeView(withIdentifier: tableColumn.identifier, owner: nil) as? ReportCell
            let cell = reused ?? ReportCell(column)
            cell.show(rows[row])
            return cell
        }

        func tableView(_ tableView: NSTableView, sortDescriptorsDidChange oldDescriptors: [NSSortDescriptor]) {
            parent.order = tableView.sortDescriptors.compactMap { descriptor in
                descriptor.key.flatMap(Column.init)?.comparator(descriptor.ascending ? .forward : .reverse)
            }
        }

        func tableViewSelectionDidChange(_ notification: Notification) {
            guard !isUpdating, let table else { return }
            parent.selection = rows.indices.contains(table.selectedRow) ? rows[table.selectedRow].id : nil
        }

        func menuNeedsUpdate(_ menu: NSMenu) {
            menu.removeAllItems()
            guard clickedRow != nil else { return }
            add("Show in Finder", symbol: "folder", action: #selector(revealClickedRow), to: menu)
            add("Copy Path", symbol: "document.on.document", action: #selector(copyClickedPath), to: menu)
        }

        private func add(_ title: String, symbol: String, action: Selector, to menu: NSMenu) {
            let item = menu.addItem(withTitle: title, action: action, keyEquivalent: "")
            item.target = self
            item.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
        }

        private var clickedRow: ReportRow? {
            guard let table, rows.indices.contains(table.clickedRow) else { return nil }
            return rows[table.clickedRow]
        }

        @objc func revealClickedRow() {
            if let clickedRow { Finder.reveal(URL(filePath: clickedRow.path)) }
        }

        @objc private func copyClickedPath() {
            guard let clickedRow else { return }
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(clickedRow.path, forType: .string)
        }
    }
}

/// One cell of the report table: text, with a symbol in the name and status columns.
private final class ReportCell: NSTableCellView {
    private let column: ReportTable.Column
    private let label = NSTextField(labelWithString: "")
    private let symbol = NSImageView()
    private var tint = NSColor.labelColor

    init(_ column: ReportTable.Column) {
        self.column = column
        super.init(frame: .zero)
        identifier = NSUserInterfaceItemIdentifier(column.rawValue)
        label.lineBreakMode = column == .destination ? .byTruncatingHead : .byTruncatingTail
        label.textColor = column == .name || column == .status ? .labelColor : .secondaryLabelColor
        if column == .size {
            label.alignment = .right
            label.font = .monospacedDigitSystemFont(ofSize: NSFont.systemFontSize, weight: .regular)
        }
        label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        label.translatesAutoresizingMaskIntoConstraints = false
        addSubview(label)
        textField = label
        var constraints = [
            label.centerYAnchor.constraint(equalTo: centerYAnchor),
            label.trailingAnchor.constraint(equalTo: trailingAnchor),
        ]
        if column == .name || column == .status {
            symbol.translatesAutoresizingMaskIntoConstraints = false
            addSubview(symbol)
            imageView = symbol
            constraints += [
                symbol.leadingAnchor.constraint(equalTo: leadingAnchor),
                symbol.centerYAnchor.constraint(equalTo: centerYAnchor),
                symbol.widthAnchor.constraint(equalToConstant: 18),
                label.leadingAnchor.constraint(equalTo: symbol.trailingAnchor, constant: 6),
            ]
        } else {
            constraints.append(label.leadingAnchor.constraint(equalTo: leadingAnchor))
        }
        NSLayoutConstraint.activate(constraints)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("Cells are made in code") }

    override var backgroundStyle: NSView.BackgroundStyle {
        didSet { applyTint() }
    }

    func show(_ row: ReportRow) {
        switch column {
        case .name:
            label.stringValue = row.name
            symbol.image = NSImage(systemSymbolName: row.kind.symbolName, accessibilityDescription: row.kindName)
        case .kind:
            label.stringValue = row.kindName
        case .size:
            label.stringValue = row.bytes.fileSize
        case .status:
            label.stringValue = row.error ?? row.status.title
            symbol.image = NSImage(systemSymbolName: row.status.symbolName, accessibilityDescription: nil)
            tint = row.status.color
            toolTip = label.stringValue
        case .destination:
            label.stringValue = row.path
            toolTip = row.path
        }
        applyTint()
    }

    private func applyTint() {
        symbol.contentTintColor = backgroundStyle == .emphasized ? .alternateSelectedControlTextColor : tint
    }
}

private extension ReportRow.Status {
    var title: String {
        switch self {
        case .verified: "Verified"
        case .existing: "Already there"
        case .failed: "Failed"
        case .missing: "Missing"
        case .mismatched: "Changed"
        case .unreachable: "Not connected"
        }
    }

    var symbolName: String {
        switch self {
        case .verified, .existing: "checkmark.circle.fill"
        case .failed, .mismatched: "exclamationmark.circle.fill"
        case .missing: "questionmark.circle.fill"
        case .unreachable: "externaldrive.badge.xmark"
        }
    }

    var color: NSColor {
        switch self {
        case .verified: .systemGreen
        case .existing, .unreachable: .secondaryLabelColor
        case .failed, .mismatched: .systemRed
        case .missing: .systemOrange
        }
    }
}
