import SwiftUI

/// The result of an ingest that has just ended.
struct IngestSummary: View {
    @Environment(AppModel.self) private var model
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let session: SourceSession
    let run: IngestRun
    @State private var isDrawn = false
    @State private var width: CGFloat = 0

    var body: some View {
        Form {
            Section {
            } header: {
                result
            }
            if let report = run.report {
                Section {
                    ForEach(report.destinations, id: \.path) { destination in
                        DestinationLink(path: destination.path, detail: Self.counts(destination))
                    }
                } header: {
                    Text("Copied to").font(.headline).foregroundStyle(.primary)
                }
            }
            if !run.failures.isEmpty {
                Section("Problems") {
                    ForEach(run.failures) { FailureRow(path: $0.path, error: $0.error) }
                }
            }
        }
        .formStyle(.grouped)
        .scrollBounceBehavior(.basedOnSize)
        .contentMargins(.horizontal, max(0, (width - 560) / 2), for: .scrollContent)
        .onGeometryChange(for: CGFloat.self, of: \.size.width) { width = $0 }
        .safeAreaBar(edge: .bottom) { actions }
        .onAppear { isDrawn = true }
    }

    private var result: some View {
        VStack(spacing: 8) {
            OutcomeSymbol(outcome: outcome)
                .font(.system(size: 56))
                .symbolEffect(.drawOn.byLayer, isActive: !isDrawn && !reduceMotion)
                .padding(.bottom, 4)
            Text(headline)
                .font(.title.weight(.semibold))
                .foregroundStyle(.primary)
            Text(detail)
                .font(.body)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            if let note = run.report?.addedFilesNote {
                ProblemLabel(message: note)
                    .foregroundStyle(.primary)
                    .padding(.top, 4)
            }
        }
        .multilineTextAlignment(.center)
        .monospacedDigit()
        .frame(maxWidth: .infinity)
        .padding(.top, 24)
        .padding(.bottom, 20)
    }

    private var actions: some View {
        HStack {
            if let report = run.report {
                Button("View Report") { model.selection = .report(report.jobId) }
            }
            if session.source.isVolume {
                Button("Eject") { model.eject(session.source) }
                    .disabled(!model.canEject(session.source))
            }
            Button("Done") { model.dismissRun(of: session) }
                .keyboardShortcut(.defaultAction)
        }
        .controlSize(.large)
        .padding(.vertical, 20)
    }

    private var outcome: Outcome { run.report?.outcome ?? (wasCancelled ? .cancelled : .failed) }

    private var headline: String { run.report?.headline ?? (wasCancelled ? "Ingest cancelled" : "Ingest failed") }

    /// A cancel that lands before the first file is copied leaves no report.
    private var wasCancelled: Bool {
        if case .failed(let error) = run.state { error.code == EngineError.cancelled } else { false }
    }

    private var detail: String {
        if let report = run.report { return report.detail }
        if case .failed(let error) = run.state { return error.message }
        return ""
    }

    private static func counts(_ destination: Report.Destination) -> String {
        let parts = [
            (destination.verified.files, "verified"), (destination.existing.files, "already there"),
            (destination.failed.files, "failed"),
        ]
        return parts.filter { $0.0 > 0 }.map { "\($0.0.formatted()) \($0.1)" }.joined(separator: ", ")
    }
}
