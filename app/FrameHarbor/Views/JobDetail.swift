import SwiftUI

/// An ingest that Raycast or the command line started.
struct JobDetail: View {
    @Environment(AppModel.self) private var model
    let job: Job
    @State private var isCancelling = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            IngestProgressView(
                source: job.source, progress: job.progress, bytesPerSecond: job.progress?.bytesPerSec,
                isCancelling: isCancelling
            ) {
                isCancelling = true
                model.cancel(job)
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 16)
            Divider()
            Form {
                Section("Copying to") {
                    ForEach(job.destinations, id: \.self) { DestinationLink(path: $0) }
                }
                Section {
                    LabeledContent("Started", value: job.startedAt.formatted(date: .abbreviated, time: .shortened))
                    LabeledContent("Source", value: job.source.path)
                } footer: {
                    Text("This ingest was started outside the app.")
                }
            }
            .formStyle(.grouped)
        }
        .navigationTitle(job.source.name)
        .toolbar(removing: .title)
    }
}
