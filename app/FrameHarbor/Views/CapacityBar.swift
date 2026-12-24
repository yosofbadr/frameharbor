import SwiftUI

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
        VStack(alignment: .leading, spacing: 10) {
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
            .frame(height: 8)
            .background(.quaternary)
            .clipShape(.capsule)
            .accessibilityHidden(true)

            Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 12, verticalSpacing: 6) {
                ForEach(segments) { entry($0.id, bytes: $0.bytes, style: AnyShapeStyle($0.color)) }
                if let free { entry("Available", bytes: free, style: AnyShapeStyle(.quaternary)) }
            }
        }
    }

    private func entry(_ name: String, bytes: Int64, style: AnyShapeStyle) -> some View {
        GridRow {
            HStack(spacing: 6) {
                Circle()
                    .fill(style)
                    .frame(width: 8, height: 8)
                Text(name)
            }
            Text(bytes.fileSize)
                .foregroundStyle(.secondary)
                .monospacedDigit()
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(name), \(bytes.fileSize)")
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

/// A reminder that this card was copied before. It never stands in the way of
/// another ingest.
struct LastIngestLink: View {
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
