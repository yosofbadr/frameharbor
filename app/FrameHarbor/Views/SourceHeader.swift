import SwiftUI

struct SourceHeader: View {
    let source: Source
    let contents: CardContents

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 12) {
                SourceIcon(source: source)
                VStack(alignment: .leading, spacing: 2) {
                    Text(source.name)
                        .font(.title2.weight(.semibold))
                    ViewThatFits(in: .horizontal) {
                        HStack(spacing: 12) { details(subtitle) }
                        HStack(spacing: 12) { details(shortSubtitle) }
                        VStack(alignment: .leading, spacing: 2) { details(shortSubtitle) }
                    }
                    .foregroundStyle(.secondary)
                }
                .lineLimit(1)
                Spacer(minLength: 12)
                VStack(alignment: .trailing, spacing: 2) {
                    Text(contents.summary.bytes.fileSize)
                        .font(.title2)
                    Text(contents.summary.files.counted("file"))
                        .foregroundStyle(.secondary)
                }
                .monospacedDigit()
                .lineLimit(1)
                .layoutPriority(1)
            }
            CapacityBar(source: source, scan: contents.summary)
        }
    }

    @ViewBuilder
    private func details(_ text: String) -> some View {
        if !text.isEmpty { Text(text).help(subtitle) }
        if let lastIngest = source.lastIngest { LastIngestLink(lastIngest: lastIngest) }
    }

    private var subtitle: String {
        [source.camera, contents.summary.captured?.dates].compactMap(\.self).joined(separator: " · ")
    }

    /// Leaves out the camera, which the sidebar names as well.
    private var shortSubtitle: String { contents.summary.captured?.dates ?? subtitle }
}

/// A reminder that this card was copied before. It never stands in the way of
/// another ingest.
private struct LastIngestLink: View {
    @Environment(AppModel.self) private var model
    let lastIngest: Source.LastIngest

    var body: some View {
        Button {
            model.selection = .report(lastIngest.jobId)
        } label: {
            HStack(spacing: 4) {
                OutcomeSymbol(outcome: lastIngest.outcome)
                Text(lastIngest.summary)
                Image(systemName: "chevron.forward")
                    .imageScale(.small)
                    .foregroundStyle(.tertiary)
                    .accessibilityHidden(true)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .fixedSize()
        .help("Show the report from \(lastIngest.finishedAt.formatted(date: .long, time: .shortened))")
    }
}

struct SourceIcon: View {
    let source: Source

    var body: some View {
        Image(nsImage: NSWorkspace.shared.icon(forFile: source.path))
            .resizable()
            .frame(width: 48, height: 48)
            .accessibilityHidden(true)
    }
}

/// How the volume is filled, in the manner of the storage bar in Finder.
struct CapacityBar: View {
    private struct Segment: Identifiable {
        var id: String
        var bytes: Int64
        var color: Color
    }

    private let segments: [Segment]
    private let total: Int64
    private let free: Int64?

    init(source: Source, scan: Scan) {
        var segments = scan.kinds.filter { $0.bytes > 0 }.reduce(into: [Segment]()) { segments, kind in
            // Sidecars are too small to see, so they count as other files.
            let isMinor = kind.kind == .sidecar || kind.kind == .other
            let name = isMinor ? "Other" : kind.kind.pluralName
            if let index = segments.firstIndex(where: { $0.id == name }) {
                segments[index].bytes += kind.bytes
            } else {
                segments.append(Segment(id: name, bytes: kind.bytes, color: Self.color(of: kind.kind)))
            }
        }
        if source.isVolume, let capacity = source.totalBytes, let free = source.freeBytes {
            let unlisted = capacity - free - scan.bytes
            if unlisted > capacity / 200 {
                if let index = segments.firstIndex(where: { $0.id == "Other" }) {
                    segments[index].bytes += unlisted
                } else {
                    segments.append(Segment(id: "Other", bytes: unlisted, color: .gray))
                }
            }
            total = max(capacity, 1)
            self.free = free
        } else {
            total = max(scan.bytes, 1)
            free = nil
        }
        self.segments = segments
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            GeometryReader { geometry in
                HStack(spacing: 1) {
                    ForEach(segments) { segment in
                        Rectangle()
                            .fill(segment.color)
                            .frame(width: max(2, geometry.size.width * Double(segment.bytes) / Double(total)))
                    }
                    Spacer(minLength: 0)
                }
            }
            .frame(height: 14)
            .background(.quaternary)
            .clipShape(.rect(cornerRadius: 4))
            .accessibilityHidden(true)

            ViewThatFits(in: .horizontal) {
                legend(showsSizes: true)
                legend(showsSizes: false)
            }
            .font(.callout)
        }
    }

    private func legend(showsSizes: Bool) -> some View {
        HStack(spacing: 16) {
            ForEach(segments) { segment in
                entry(segment.id, bytes: segment.bytes, style: AnyShapeStyle(segment.color), showsSize: showsSizes)
            }
            if let free {
                entry("Available", bytes: free, style: AnyShapeStyle(.quaternary), showsSize: showsSizes)
            }
        }
        .fixedSize()
    }

    private func entry(_ name: String, bytes: Int64, style: AnyShapeStyle, showsSize: Bool) -> some View {
        HStack(spacing: 5) {
            Circle()
                .fill(style)
                .frame(width: 8, height: 8)
            Text(name)
            if showsSize {
                Text(bytes.fileSize)
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(name), \(bytes.fileSize)")
        .help("\(name): \(bytes.fileSize)")
    }

    private static func color(of kind: MediaKind) -> Color {
        switch kind {
        case .raw: .blue
        case .photo: .teal
        case .video: .purple
        case .audio: .orange
        case .sidecar, .other: .gray
        }
    }
}
