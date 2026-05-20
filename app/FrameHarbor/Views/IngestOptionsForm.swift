import SwiftUI

struct IngestOptionsForm: View {
    @Environment(AppModel.self) private var model
    let session: SourceSession

    var body: some View {
        @Bindable var session = session
        Form {
            DestinationSection(destinations: $session.options.destinations, plan: session.plan)

            Section("Folders") {
                LayoutPicker(layout: $session.options.layout)
                if session.options.usesName(in: model.catalog) {
                    TextField("Shoot name", text: $session.options.name, prompt: Text("Optional"))
                }
            }

            if session.source.isVolume {
                Section {
                    Toggle("Eject when verified", isOn: $session.options.eject)
                }
            }

            if !session.options.destinations.isEmpty, !session.hasInvalidLayout {
                PlanSection(session: session)
            }

            if !session.hasInvalidLayout, session.options.differs(from: model.defaultOptions) {
                Section {
                    Button("Save as Defaults") { model.saveDefaults(session.options) }
                        .help("Use these options for every new card")
                }
            }
        }
        .formStyle(.grouped)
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
        .padding(.horizontal, 20)
        .padding(.vertical, 12)
    }

    private var startTitle: String {
        guard let count = session.planSummary?.newFiles, count > 0 else { return "Ingest" }
        return "Ingest \(count.counted("File"))"
    }
}

private struct PlanSection: View {
    let session: SourceSession

    var body: some View {
        Section {
            if let summary = session.planSummary, let plan = session.plan {
                LabeledContent("New files") { figure(summary.newFiles.formatted()) }
                LabeledContent("Already there") { figure(summary.existingFiles.formatted()) }
                LabeledContent("To copy") { figure(summary.bytesToCopy.fileSize) }
                ForEach(summary.breakdown, id: \.path) { destination in
                    LabeledContent(Volume.name(of: destination.path)) {
                        figure("\(destination.copy.files.formatted()) new, \(destination.copy.bytes.fileSize)")
                    }
                    .font(.callout)
                    .foregroundStyle(.secondary)
                }
                ForEach(plan.generalProblems, id: \.self) { ProblemLabel(message: $0.message) }
            } else if let error = session.planError {
                ProblemLabel(message: error.message)
            } else {
                LabeledContent("Checking the destination") { ProgressView().controlSize(.small) }
            }
        } header: {
            HStack {
                Text("Summary")
                Spacer()
                if session.isPlanning, session.plan != nil {
                    ProgressView()
                        .controlSize(.mini)
                }
            }
        }
    }

    private func figure(_ text: String) -> some View {
        Text(text)
            .monospacedDigit()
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
