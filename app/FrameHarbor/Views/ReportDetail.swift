import SwiftUI

struct ReportDetail: View {
    let report: ReportModel
    @State private var selection: ReportRow.ID?

    var body: some View {
        @Bindable var model = report
        Group {
            switch report.state {
            case .loading:
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            case .failed(let error):
                ContentUnavailableView {
                    Label("Report not available", systemImage: "doc.questionmark")
                } description: {
                    Text(error.message)
                }
            case .loaded(let summary):
                VStack(spacing: 0) {
                    ReportHeader(summary: summary, report: report)
                        .padding(.horizontal, 20)
                        .padding(.vertical, 16)
                    Divider()
                    table
                }
                .searchable(text: $model.query.search, prompt: "Search files")
                .toolbar { toolbar(summary) }
            }
        }
        .navigationTitle(title)
        .toolbar(removing: .title)
        .task { await report.load() }
        .task(id: report.query) { await report.arrange() }
    }

    private var title: String {
        if case .loaded(let summary) = report.state { summary.name ?? summary.source.name } else { "Report" }
    }

    private var table: some View {
        @Bindable var model = report
        return ReportTable(rows: report.visibleRows, selection: $selection, order: $model.query.order)
            .overlay {
                if report.visibleRows.isEmpty, !report.query.search.isEmpty {
                    ContentUnavailableView.search(text: report.query.search)
                } else if report.visibleRows.isEmpty {
                    ContentUnavailableView(
                        report.query.onlyProblems ? "No problems" : "No files",
                        systemImage: report.query.onlyProblems ? "checkmark.circle" : "doc")
                }
            }
    }

    @ToolbarContentBuilder
    private func toolbar(_ summary: Report) -> some ToolbarContent {
        @Bindable var model = report
        ToolbarItem(placement: .principal) {
            Picker("Show", selection: $model.query.onlyProblems) {
                Text("All").tag(false)
                Text("Problems").tag(true)
            }
            .pickerStyle(.segmented)
            .help("Choose which files the table shows")
        }
        ToolbarItemGroup {
            Button("Show in Finder", systemImage: "folder") {
                if let row = row(selection) {
                    reveal(row)
                } else if let destination = summary.destinations.first {
                    Finder.open(URL(filePath: destination.path, directoryHint: .isDirectory))
                }
            }
            .help("Show the selected file, or the destination, in Finder")
            Button("Verify Again", systemImage: "checkmark.arrow.trianglehead.counterclockwise") { report.verify() }
                .disabled(report.isVerifying || summary.outcome == .failed)
                .help("Read every copied file again and compare it with the report")
        }
    }

    private func row(_ id: ReportRow.ID?) -> ReportRow? {
        id.flatMap { report.rows.indices.contains($0) ? report.rows[$0] : nil }
    }

    private func reveal(_ row: ReportRow) {
        Finder.reveal(URL(filePath: row.path))
    }
}

private struct ReportHeader: View {
    let summary: Report
    let report: ReportModel

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 12) {
                OutcomeSymbol(outcome: summary.outcome)
                    .font(.system(size: 36))
                    .frame(width: 48)
                VStack(alignment: .leading, spacing: 2) {
                    Text(summary.headline)
                        .font(.title2.weight(.semibold))
                    Text(subtitle)
                        .foregroundStyle(.secondary)
                }
                .lineLimit(1)
            }
            if let error = summary.error { ProblemLabel(message: error) }
            facts
            if let note = summary.addedFilesNote {
                ProblemLabel(message: note)
                    .padding(.leading, 60)
            }
            if let verification = report.verification {
                VerificationStatus(verification: verification, cancel: report.cancelVerification)
                    .padding(.leading, 60)
            }
        }
        // The window derives its minimum height from the narrowest layout, where
        // wrapped messages would be taller than the screen.
        .frame(minWidth: 480, maxWidth: .infinity, alignment: .leading)
        .monospacedDigit()
    }

    private var subtitle: String {
        [
            summary.name, summary.source.name, summary.source.camera,
            summary.startedAt.formatted(date: .abbreviated, time: .shortened),
        ].compactMap(\.self).joined(separator: " · ")
    }

    private var facts: some View {
        Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 10, verticalSpacing: 4) {
            ForEach(summary.destinations, id: \.path) { destination in
                row(destination.path == summary.destinations.first?.path ? "Copied to" : "") {
                    HStack(spacing: 8) {
                        value(destination.path)
                        if !destination.manifests.isEmpty { ManifestLink(manifests: destination.manifests) }
                    }
                }
                if let error = destination.mhlError {
                    row("") { ProblemLabel(message: "The ASC MHL manifest was not written. \(error)") }
                }
            }
            row("Files") { value(files) }
            row("Time") { value(time) }
        }
        .font(.callout)
        .padding(.leading, 60)
    }

    private func row(_ name: String, @ViewBuilder content: () -> some View) -> some View {
        GridRow {
            Text(name)
                .foregroundStyle(.secondary)
                .gridColumnAlignment(.trailing)
            content()
        }
    }

    private func value(_ text: String) -> some View {
        Text(text)
            .lineLimit(1)
            .truncationMode(.middle)
            .textSelection(.enabled)
    }

    private var files: String {
        let totals = summary.totals
        var parts = ["\(totals.files.formatted()) on the source, \(totals.bytes.fileSize)"]
        if totals.verified > 0 { parts.append("\(totals.verified.formatted()) verified") }
        if totals.existing > 0 { parts.append("\(totals.existing.formatted()) already there") }
        if totals.failed > 0 { parts.append("\(totals.failed.formatted()) failed") }
        return parts.joined(separator: " · ")
    }

    private var time: String {
        let elapsed = summary.durationSecs.elapsedTime
        return [elapsed.prefix(1).uppercased() + elapsed.dropFirst(), summary.bytesPerSec?.transferSpeed]
            .compactMap(\.self).joined(separator: " · ")
    }
}

private struct ManifestLink: View {
    let manifests: [URL]

    var body: some View {
        HStack(spacing: 4) {
            Text("ASC MHL written")
                .foregroundStyle(.secondary)
            Button("Show Manifest in Finder", systemImage: "magnifyingglass.circle.fill") {
                Finder.reveal(manifests)
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.borderless)
            .help("Show the ASC MHL manifest in Finder")
        }
        .fixedSize()
    }
}

private struct VerificationStatus: View {
    let verification: ReportModel.Verification
    let cancel: () -> Void

    var body: some View {
        switch verification {
        case .running(let progress):
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    ProgressView(value: progress?.fraction ?? 0)
                        .accessibilityLabel("Verification progress")
                    Button("Stop", systemImage: "xmark.circle.fill", action: cancel)
                        .labelStyle(.iconOnly)
                        .buttonStyle(.borderless)
                        .help("Stop checking")
                }
                Text(status(progress))
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
        case .finished(let result):
            Label {
                HStack(spacing: 8) {
                    Text(result.headline)
                        .fontWeight(.medium)
                    if let detail = result.detail {
                        Text(detail)
                            .foregroundStyle(.secondary)
                    }
                }
            } icon: {
                OutcomeSymbol(outcome: result.isClean ? .verified : .incomplete)
            }
        case .failed(let error):
            ProblemLabel(message: error.message)
        }
    }

    private func status(_ progress: VerifyEvent.Progress?) -> String {
        guard let progress else { return "Starting…" }
        let files = "Checked \(progress.filesDone.formatted()) of \(progress.filesTotal.counted("file"))"
        return [files, progress.bytesPerSec?.transferSpeed, progress.etaSecs?.remainingTime]
            .compactMap(\.self).joined(separator: " · ")
    }
}
