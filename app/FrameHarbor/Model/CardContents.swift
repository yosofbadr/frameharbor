import Foundation

enum MediaFilter: String, CaseIterable, Identifiable, Sendable {
    case all, photos, video

    var id: Self { self }

    func includes(_ kind: MediaKind) -> Bool {
        switch self {
        case .all: true
        case .photos: kind == .photo || kind == .raw
        case .video: kind == .video
        }
    }
}

/// One cell in the grid: a single file, or a raw file and the JPEG shot with it.
struct MediaItem: Identifiable, Hashable, Sendable {
    /// The file that supplies the thumbnail.
    var path: String
    var name: String
    var kind: MediaKind
    var bytes: Int64
    var captured: Date
    /// Every file this cell stands for.
    var files: [String]
    var isRawPair: Bool

    var id: String { path }
}

struct MediaDay: Identifiable, Hashable, Sendable {
    var date: Date
    var items: [MediaItem]

    var id: Date { date }
}

/// A scan, arranged for display.
struct CardContents: Sendable {
    /// The scan without its entries, which live on in `days`.
    let summary: Scan
    let days: [MediaDay]
    /// Files that are copied but have nothing to show in the grid.
    let hiddenFiles: Int

    init(scan: Scan, calendar: Calendar = .current) {
        let entries = scan.entries ?? []
        let visible = entries.filter { $0.kind != .sidecar && $0.kind != .other }
        hiddenFiles = entries.count - visible.count
        days = Dictionary(grouping: Self.pair(visible)) { calendar.startOfDay(for: $0.captured) }
            .map { MediaDay(date: $0.key, items: $0.value) }
            .sorted { $0.date < $1.date }
        var summary = scan
        summary.entries = nil
        self.summary = summary
    }

    func days(matching filter: MediaFilter) -> [MediaDay] {
        guard filter != .all else { return days }
        return days.compactMap { day in
            let items = day.items.filter { filter.includes($0.kind) }
            return items.isEmpty ? nil : MediaDay(date: day.date, items: items)
        }
    }

    /// Joins a raw file with the developed photo that has the same folder and
    /// stem. Everything else becomes an item of its own.
    static func pair(_ entries: [Scan.Entry]) -> [MediaItem] {
        var items: [MediaItem] = []
        for group in Dictionary(grouping: entries, by: { ($0.path as NSString).deletingPathExtension }).values {
            let raws = group.filter { $0.kind == .raw }
            let photos = group.filter { $0.kind == .photo }
            if raws.count == 1, photos.count == 1 {
                items.append(MediaItem(raw: raws[0], photo: photos[0]))
                items += group.filter { $0.kind != .raw && $0.kind != .photo }.map(MediaItem.init)
            } else {
                items += group.map(MediaItem.init)
            }
        }
        return items.sorted { ($0.captured, $0.path) < ($1.captured, $1.path) }
    }
}

extension MediaItem {
    init(_ entry: Scan.Entry) {
        self.init(
            path: entry.path, name: (entry.path as NSString).lastPathComponent, kind: entry.kind,
            bytes: entry.bytes, captured: entry.captured, files: [entry.path], isRawPair: false)
    }

    fileprivate init(raw: Scan.Entry, photo: Scan.Entry) {
        let name = (photo.path as NSString).lastPathComponent
        self.init(
            path: photo.path, name: (name as NSString).deletingPathExtension, kind: .photo,
            bytes: photo.bytes, captured: photo.captured, files: [photo.path, raw.path], isRawPair: true)
    }

    /// The least reassuring status among the item's files, or nil while any of
    /// them is still unsettled.
    func status(in statuses: [String: FileStatus]) -> FileStatus? {
        let settled = files.compactMap { statuses[$0] }
        if settled.contains(.failed) { return .failed }
        guard settled.count == files.count else { return nil }
        return settled.contains(.verified) ? .verified : .existing
    }
}
