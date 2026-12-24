import SwiftUI

/// Floats over the grid while files are being copied.
struct IngestProgressPanel: View {
    /// How far the grid has to scroll clear of the panel.
    static let clearance = 150.0

    let source: Source
    let run: IngestRun

    var body: some View {
        IngestProgressView(
            source: source, progress: run.progress, settledFiles: run.statuses.count,
            bytesPerSecond: run.bytesPerSecond, isCancelling: run.isCancelling, cancel: run.cancel
        )
        .floatingPanel()
    }
}

/// Progress of any ingest, whether the app started it or another program did.
struct IngestProgressView: View {
    let source: Source
    let progress: IngestProgress?
    /// Files whose own event has arrived. Progress events are throttled, so
    /// this count can be ahead of theirs, and the inspector shows it.
    var settledFiles = 0
    let bytesPerSecond: Double?
    let isCancelling: Bool
    let cancel: () -> Void
    @State private var isNarrow = false

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(.headline)
                    Text(isNarrow ? joined(files) : joined(files, remaining))
                        .foregroundStyle(.secondary)
                        .monospacedDigit()
                }
                .lineLimit(1)
                Spacer(minLength: 12)
                Button("Cancel", action: cancel)
                    .disabled(isCancelling)
                    .help("Stop copying. Finished files are kept.")
            }
            ProgressView(value: progress?.fraction ?? 0)
                .accessibilityLabel("Ingest progress")
            Group {
                if isNarrow {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(joined(transferred))
                        Text(joined(speed, remaining))
                    }
                } else {
                    ViewThatFits(in: .horizontal) {
                        HStack {
                            current
                            Spacer(minLength: 16)
                            figures
                        }
                        figures
                    }
                }
            }
            .font(.callout)
            .foregroundStyle(.secondary)
            .monospacedDigit()
            .lineLimit(1)
        }
        .onGeometryChange(for: Bool.self) { $0.size.width < 440 } action: { isNarrow = $0 }
    }

    private var title: String {
        if isCancelling { return "Cancelling…" }
        return switch progress?.phase {
        case nil: "Preparing \(source.name)…"
        case .copying: "Copying \(source.name)"
        case .verifying: "Verifying \(source.name)"
        case .finishing: "Finishing \(source.name)"
        }
    }

    private var files: String? {
        progress.map { "\(max($0.filesDone, settledFiles).formatted()) of \($0.filesTotal.counted("file"))" }
    }

    private var remaining: String? {
        guard !isCancelling, progress?.phase != .finishing else { return nil }
        return progress?.etaSecs?.remainingTime
    }

    private var transferred: String? {
        progress.map {
            "\($0.bytesCopied.fileSize) of \($0.bytesTotal.fileSize) copied · \($0.bytesVerified.fileSize) verified"
        }
    }

    private var speed: String? { progress == nil ? nil : bytesPerSecond?.transferSpeed }

    private var current: some View {
        Text(progress?.current ?? " ")
            .truncationMode(.middle)
            .frame(minWidth: 120, alignment: .leading)
    }

    private var figures: some View {
        Text(joined(transferred, speed))
            .layoutPriority(1)
    }

    /// Never empty, so that the line keeps its height while there is nothing to
    /// say yet.
    private func joined(_ parts: String?...) -> String {
        let text = parts.compactMap(\.self).joined(separator: " · ")
        return text.isEmpty ? " " : text
    }
}
