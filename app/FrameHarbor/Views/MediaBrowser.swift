import QuickLook
import SwiftUI

/// The thumbnail grid of a source with its filter applied.
struct MediaBrowser: View {
    let session: SourceSession
    let contents: CardContents
    @Binding var tileWidth: Double
    var bottomInset = 0.0
    @State private var preview: URL?

    var body: some View {
        let days = contents.days(matching: session.filter)
        if days.isEmpty {
            ContentUnavailableView {
                Label(emptyTitle, systemImage: session.filter == .video ? "video" : "photo.on.rectangle")
            } description: {
                if contents.summary.files > 0, session.filter == .all {
                    Text("There are no photos or clips to show, but all \(contents.summary.files.counted("file")) can be copied.")
                }
            }
        } else {
            MediaGrid(
                root: session.id, days: days, tileWidth: tileWidth, statuses: session.run?.statuses ?? [:],
                bottomInset: bottomInset, preview: $preview
            ) { factor in
                tileWidth = TileWidth.scaled(tileWidth, by: factor)
            }
                .quickLookPreview($preview, in: previewable(days))
        }
    }

    private var emptyTitle: String {
        if contents.summary.files == 0 { return "\(session.source.name) is empty" }
        return switch session.filter {
        case .all: "No media files"
        case .photos: "No photos"
        case .video: "No video"
        }
    }

    /// Building ten thousand URLs is only worth it while the panel is open.
    private func previewable(_ days: [MediaDay]) -> [URL] {
        guard preview != nil else { return [] }
        return days.flatMap(\.items).map { URL(filePath: session.id + "/" + $0.path) }
    }
}
