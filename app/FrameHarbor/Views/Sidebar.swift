import SwiftUI

struct Sidebar: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        @Bindable var model = model
        List(selection: $model.selection) {
            Section("Sources") {
                ForEach(model.sources) { source in
                    if let session = model.sessions[source.path] {
                        SourceRow(session: session)
                            .tag(SidebarItem.source(source.path))
                    }
                }
                if model.sources.isEmpty {
                    Text("No cards or drives")
                        .foregroundStyle(.secondary)
                        .selectionDisabled()
                }
            }
            if !model.foreignJobs.isEmpty || !model.history.isEmpty {
                Section("History") {
                    ForEach(model.foreignJobs) { job in
                        JobRow(job: job)
                            .tag(SidebarItem.job(job.jobId))
                    }
                    ForEach(model.history) { report in
                        ReportRowLabel(report: report)
                            .tag(SidebarItem.report(report.jobId))
                    }
                }
            }
        }
        .onDeleteCommand {
            if case .source(let path) = model.selection { model.removeFolder(path) }
        }
        .scrollEdgeEffectStyle(.hard, for: .bottom)
        .safeAreaBar(edge: .bottom, spacing: 0) {
            HStack {
                Button {
                    AddFolderButton.chooseFolder(for: model)
                } label: {
                    Label("Add Folder", systemImage: "plus")
                }
                .buttonStyle(.borderless)
                .help("Copy from a folder instead of a card")
                Spacer()
            }
            .padding(12)
        }
    }
}

private struct SourceRow: View {
    @Environment(AppModel.self) private var model
    let session: SourceSession

    var body: some View {
        let source = session.source
        HStack(spacing: 6) {
            Label(source.name, systemImage: source.symbolName)
                .lineLimit(1)
            Spacer(minLength: 0)
            accessory
        }
        .opacity(session.isMounted ? 1 : 0.5)
        .help(help)
        .contextMenu {
            Button("Show in Finder", systemImage: "folder") { Finder.open(source.url) }
                .disabled(!session.isMounted)
            if source.isVolume {
                Button("Eject", systemImage: "eject") { model.eject(source) }
                    .disabled(!model.canEject(source))
            }
            if model.isFolder(source) {
                Button("Remove from Sidebar", systemImage: "minus.circle") { model.removeFolder(source.path) }
                    .disabled(session.run?.isActive == true)
            }
        }
    }

    private var help: String {
        let state: String? = session.isMounted ? session.source.camera : "Ejected"
        return [state, session.source.path].compactMap(\.self).joined(separator: "\n")
    }

    @ViewBuilder
    private var accessory: some View {
        if let run = session.run, run.isActive {
            ProgressView(value: run.progress?.fraction ?? 0)
                .progressViewStyle(.circular)
                .controlSize(.small)
                .accessibilityLabel("Ingest progress")
        } else if model.ejecting.contains(session.id) {
            ProgressView()
                .controlSize(.small)
        } else {
            if case .loaded(let contents) = session.contents {
                Text(contents.summary.files, format: .number)
                    .foregroundStyle(.tertiary)
                    .monospacedDigit()
                    .accessibilityLabel(contents.summary.files.counted("file"))
            }
            if model.canEject(session.source) {
                Button("Eject \(session.source.name)", systemImage: "eject.fill") { model.eject(session.source) }
                    .labelStyle(.iconOnly)
                    .buttonStyle(.borderless)
                    .foregroundStyle(.secondary)
                    .controlSize(.small)
                    .help("Eject \(session.source.name)")
            }
        }
    }
}

private struct JobRow: View {
    let job: Job

    var body: some View {
        HStack {
            Label(job.source.name, systemImage: "arrow.down.circle")
                .lineLimit(1)
            Spacer(minLength: 0)
            ProgressView(value: job.progress?.fraction ?? 0)
                .progressViewStyle(.circular)
                .controlSize(.small)
                .accessibilityLabel("Ingest progress")
        }
        .help("Copying, started outside the app")
    }
}

private struct ReportRowLabel: View {
    let report: Report

    var body: some View {
        Label {
            Text(report.name ?? report.source.name)
                .lineLimit(1)
        } icon: {
            OutcomeSymbol(outcome: report.outcome)
        }
        .badge(Text(report.startedAt, format: .dateTime.day().month(.abbreviated)).foregroundStyle(.tertiary))
        .help("\(report.headline), \(report.startedAt.formatted(date: .abbreviated, time: .shortened))")
        .accessibilityElement(children: .combine)
    }
}

extension Source {
    var symbolName: String {
        if isCard { return isVolume ? "sdcard" : "folder.badge.gearshape" }
        return isVolume ? "externaldrive" : "folder"
    }
}
