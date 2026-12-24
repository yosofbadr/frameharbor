import SwiftUI

struct MainWindow: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        @Bindable var model = model
        Group {
            switch model.engineState {
            case .checking:
                Color.clear
            case .ready:
                NavigationSplitView {
                    Sidebar()
                        .navigationSplitViewColumnWidth(min: 190, ideal: 220, max: 300)
                } detail: {
                    detail
                }
                .task { await model.pollJobs() }
            case .missing:
                EngineProblemView(
                    title: "The copy engine is missing",
                    message: "FrameHarbor needs the frameharbor tool that comes inside the app. Install the app again.")
            case .incompatible(let message):
                EngineProblemView(title: "The copy engine does not fit this app", message: message)
            }
        }
        .onOpenURL { model.open($0) }
        .dropDestination(for: URL.self) { urls, _ in
            let folders = urls.filter(\.hasDirectoryPath)
            folders.forEach(model.showSource)
            return !folders.isEmpty
        }
        .alert(
            model.alert ?? "", isPresented: Binding { model.alert != nil } set: { if !$0 { model.alert = nil } }
        ) {}
    }

    @ViewBuilder
    private var detail: some View {
        switch model.selection {
        case .source(let path):
            if let session = model.sessions[path] {
                SourceDetail(session: session)
                    .id(ObjectIdentifier(session))
            } else {
                EmptyState()
            }
        case .job(let id):
            if let job = model.foreignJobs.first(where: { $0.jobId == id }) {
                JobDetail(job: job)
            } else {
                EmptyState()
            }
        case .report(let id):
            if let report = model.report(id) {
                ReportDetail(report: report)
                    .id(id)
            }
        case nil:
            EmptyState()
        }
    }
}

private struct EmptyState: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        ContentUnavailableView {
            Label(hasCard ? "No source selected" : "No card inserted", systemImage: "sdcard")
        } description: {
            Text(
                hasCard
                    ? "Select a card in the sidebar to see what is on it."
                    : "Insert a camera card, or add a folder to copy from.")
        } actions: {
            AddFolderButton(model: model)
                .labelStyle(.titleOnly)
        }
        .navigationTitle("FrameHarbor")
    }

    private var hasCard: Bool { model.volumes.contains(where: \.isCard) }
}

private struct EngineProblemView: View {
    @Environment(AppModel.self) private var model
    let title: String
    let message: String

    var body: some View {
        ContentUnavailableView {
            Label(title, systemImage: "wrench.and.screwdriver")
        } description: {
            Text(message)
        } actions: {
            Button("Try Again") { Task { await model.start() } }
        }
    }
}
