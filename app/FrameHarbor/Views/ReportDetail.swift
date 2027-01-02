import SwiftUI

struct ReportDetail: View {
    @Environment(PulseController.self) private var pulseController
    let report: ReportModel
    @AppStorage(PreferenceKey.showsReportDetails) private var showsDetails = true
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
                } actions: {
                    AppPulseErrorReportButton(
                        pulse: pulseController.pulse,
                        errorContext: "Report load failed (code: \(error.code))"
                    )
                }
            case .loaded(let summary):
                table
                    .searchable(text: $model.query.search, prompt: "Search files")
                    .inspector(isPresented: $showsDetails) {
                        ReportFacts(summary: summary, report: report)
                            .inspectorColumnWidth(min: 250, ideal: 290, max: 400)
                    }
                    .toolbar { toolbar(summary) }
            }
        }
        .navigationTitle(title)
        .navigationSubtitle(subtitle)
        .task { await report.load() }
        .task(id: report.query) { await report.arrange() }
    }

    private var title: String {
        if case .loaded(let summary) = report.state { summary.name ?? summary.source.name } else { "Report" }
    }

    private var subtitle: String {
        guard case .loaded(let summary) = report.state else { return "" }
        return "\(summary.headline) · \(summary.startedAt.formatted(date: .abbreviated, time: .shortened))"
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
        ToolbarSpacer(.fixed)
        ToolbarItem {
            Button("Details", systemImage: "sidebar.trailing") { showsDetails.toggle() }
                .help(showsDetails ? "Hide details" : "Show details")
        }
    }

    private func row(_ id: ReportRow.ID?) -> ReportRow? {
        id.flatMap { report.rows.indices.contains($0) ? report.rows[$0] : nil }
    }

    private func reveal(_ row: ReportRow) {
        Finder.reveal(URL(filePath: row.path))
    }
}

/// The inspector of a report: how the ingest went and where the copies are.
private struct ReportFacts: View {
    @Environment(PulseController.self) private var pulseController
    let summary: Report
    let report: ReportModel

    var body: some View {
        InspectorPage {
            VStack(alignment: .leading, spacing: 8) {
                Label {
                    Text(summary.headline)
                        .font(.title3.weight(.semibold))
                } icon: {
                    OutcomeSymbol(outcome: summary.outcome)
                        .font(.title2)
                }
                Text(summary.detail)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                if let note = summary.addedFilesNote { ProblemLabel(message: note) }
                if summary.outcome == .failed || summary.outcome == .incomplete {
                    AppPulseErrorReportButton(
                        pulse: pulseController.pulse,
                        errorContext: "Ingest \(summary.outcome.rawValue) (destinations: \(summary.destinations.count), failed_files: \(summary.totals.failed))"
                    )
                }
            }
            .monospacedDigit()

            if let verification = report.verification {
                DetailSection("Verified again") {
                    VerificationStatus(verification: verification, cancel: report.cancelVerification)
                }
            }

            FactGrid {
                if let name = summary.name { Fact("Name", name) }
                Fact("Source", summary.source.name)
                if let camera = summary.source.camera { Fact("Camera", camera) }
                Fact("Started", summary.startedAt.formatted(date: .abbreviated, time: .shortened))
                Fact("Took", time)
                if let speed = summary.bytesPerSec { Fact("Speed", speed.transferSpeed) }
            }

            DetailSection("Files") {
                FactGrid {
                    Fact("On the source", "\(summary.totals.files.formatted()), \(summary.totals.bytes.fileSize)")
                    Fact("Verified", summary.totals.verified.formatted())
                    Fact("Already there", summary.totals.existing.formatted())
                    if summary.totals.failed > 0 { Fact("Failed", summary.totals.failed.formatted()) }
                }
            }

            DetailSection("Copied to") {
                ForEach(summary.destinations, id: \.path) { destination in
                    VStack(alignment: .leading, spacing: 4) {
                        DestinationLink(path: destination.path)
                        if !destination.manifests.isEmpty {
                            Button("Show ASC MHL Manifest") { Finder.reveal(destination.manifests) }
                                .buttonStyle(.link)
                                .font(.callout)
                                .padding(.leading, 36)
                        }
                        if let error = destination.mhlError {
                            ProblemLabel(message: "The ASC MHL manifest was not written. \(error)")
                        }
                    }
                }
            }
        }
    }

    private var time: String {
        let elapsed = summary.durationSecs.elapsedTime
        return elapsed.prefix(1).uppercased() + elapsed.dropFirst()
    }
}

private struct VerificationStatus: View {
    @Environment(PulseController.self) private var pulseController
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
                VStack(alignment: .leading, spacing: 2) {
                    Text(result.headline)
                        .fontWeight(.medium)
                    if let detail = result.detail {
                        Text(detail)
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
            } icon: {
                OutcomeSymbol(outcome: result.isClean ? .verified : .incomplete)
            }
        case .failed(let error):
            VStack(alignment: .leading, spacing: 6) {
                ProblemLabel(message: error.message)
                AppPulseErrorReportButton(
                    pulse: pulseController.pulse,
                    errorContext: "Verification failed (code: \(error.code))"
                )
            }
        }
    }

    private func status(_ progress: VerifyEvent.Progress?) -> String {
        guard let progress else { return "Starting…" }
        let files = "Checked \(progress.filesDone.formatted()) of \(progress.filesTotal.counted("file"))"
        return [files, progress.bytesPerSec?.transferSpeed, progress.etaSecs?.remainingTime]
            .compactMap(\.self).joined(separator: " · ")
    }
}
