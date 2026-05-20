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
    }
}

private struct SourceRow: View {
    @Environment(AppModel.self) private var model
    let session: SourceSession

    var body: some View {
        let source = session.source
        HStack {
            Label {
                VStack(alignment: .leading, spacing: 1) {
                    Text(source.name)
                    if let subtitle {
                        Text(subtitle)
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    }
                }
                .lineLimit(1)
            } icon: {
                Image(systemName: source.symbolName)
            }
            Spacer(minLength: 0)
            accessory
        }
        .opacity(session.isMounted ? 1 : 0.5)
        .help(source.path)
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

    private var subtitle: String? {
        session.isMounted ? session.source.camera : "Ejected"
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
        } else if model.canEject(session.source) {
            Button("Eject \(session.source.name)", systemImage: "eject.fill") { model.eject(session.source) }
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
                .foregroundStyle(.secondary)
                .controlSize(.small)
                .help("Eject \(session.source.name)")
        }
    }
}

private struct JobRow: View {
    let job: Job

    var body: some View {
        HStack {
            Label {
                VStack(alignment: .leading, spacing: 1) {
                    Text(job.source.name)
                    Text("Copying")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }
                .lineLimit(1)
            } icon: {
                Image(systemName: "arrow.down.circle")
            }
            Spacer(minLength: 0)
            ProgressView(value: job.progress?.fraction ?? 0)
                .progressViewStyle(.circular)
                .controlSize(.small)
                .accessibilityLabel("Ingest progress")
        }
    }
}

private struct ReportRowLabel: View {
    let report: Report

    var body: some View {
        Label {
            VStack(alignment: .leading, spacing: 1) {
                Text(report.name ?? report.source.name)
                Text(report.startedAt, format: .dateTime.day().month(.abbreviated).hour().minute())
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            }
            .lineLimit(1)
        } icon: {
            OutcomeSymbol(outcome: report.outcome)
        }
        .help(report.headline)
        .accessibilityElement(children: .combine)
    }
}

extension Source {
    var symbolName: String {
        if isCard { return isVolume ? "sdcard" : "folder.badge.gearshape" }
        return isVolume ? "externaldrive" : "folder"
    }
}
