import SwiftUI

/// The inspector of a source: where its files go, and what an ingest would do.
struct IngestOptionsForm: View {
    @Environment(AppModel.self) private var model
    let session: SourceSession

    var body: some View {
        @Bindable var session = session
        InspectorPage {
            DetailSection("Destinations") {
                DestinationList(destinations: $session.options.destinations, plan: session.plan)
            }

            DetailSection("Folders") {
                LayoutPicker(layout: $session.options.layout)
                    .labelsHidden()
                if session.options.usesName(in: model.catalog) {
                    TextField("Shoot name", text: $session.options.name)
                }
            }

            if session.source.isVolume {
                Toggle("Eject when verified", isOn: $session.options.eject)
            }

            if !session.options.destinations.isEmpty, !session.hasInvalidLayout {
                PlanSection(session: session)
            }

            if case .loaded(let contents) = session.contents {
                DetailSection("Storage") {
                    CapacityBar(source: session.source, scan: contents.summary)
                }
            }

            if let lastIngest = session.source.lastIngest {
                DetailSection("Last ingest") {
                    LastIngestLink(lastIngest: lastIngest)
                }
            }

            if !session.hasInvalidLayout, session.options.differs(from: model.defaultOptions) {
                Button("Save as Defaults") { model.saveDefaults(session.options) }
                    .help("Use these options for every new card")
            }
        }
        .scrollEdgeEffectStyle(.hard, for: .bottom)
        .safeAreaBar(edge: .bottom) { startButton }
    }

    private var startButton: some View {
        VStack(spacing: 8) {
            if let blocker = session.blocker {
                Text(blocker)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Button {
                session.start()
            } label: {
                Text(startTitle)
                    .monospacedDigit()
                    .frame(maxWidth: .infinity)
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.large)
            .disabled(session.blocker != nil)
        }
        .padding(16)
    }

    private var startTitle: String {
        guard let count = session.planSummary?.newFiles, count > 0 else { return "Ingest" }
        return "Ingest \(count.counted("File"))"
    }
}

private struct PlanSection: View {
    @Environment(PulseController.self) private var pulseController
    let session: SourceSession

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                Text("Summary")
                    .font(.headline)
                if session.isPlanning, session.plan != nil {
                    ProgressView()
                        .controlSize(.mini)
                }
            }
            if let summary = session.planSummary, let plan = session.plan {
                FactGrid {
                    Fact("New files") { figure(summary.newFiles.formatted()) }
                    Fact("Already there") { figure(summary.existingFiles.formatted()) }
                    Fact("To copy") { figure(summary.bytesToCopy.fileSize) }
                    ForEach(summary.breakdown, id: \.path) { destination in
                        Fact(Volume.name(of: destination.path)) {
                            figure("\(destination.copy.files.formatted()) new, \(destination.copy.bytes.fileSize)")
                        }
                    }
                }
                ForEach(plan.generalProblems, id: \.self) { ProblemLabel(message: $0.message) }
            } else if let error = session.planError {
                VStack(alignment: .leading, spacing: 6) {
                    ProblemLabel(message: error.message)
                    AppPulseErrorReportButton(
                        pulse: pulseController.pulse,
                        errorContext: "Plan failed (code: \(error.code))"
                    )
                }
            } else {
                HStack(spacing: 6) {
                    ProgressView()
                        .controlSize(.small)
                    Text("Checking the destination")
                        .foregroundStyle(.secondary)
                }
            }
        }
    }

    private func figure(_ text: String) -> some View {
        Text(text)
            .contentTransition(.numericText())
            .animation(.default, value: text)
    }
}

struct ProblemLabel: View {
    let message: String

    var body: some View {
        Label {
            Text(message)
                .fixedSize(horizontal: false, vertical: true)
        } icon: {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(.orange)
        }
        .font(.callout)
    }
}
