import SwiftUI

/// An ingest that Raycast or the command line started.
struct JobDetail: View {
    @Environment(AppModel.self) private var model
    let job: Job
    @State private var isCancelling = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                IngestProgressView(
                    source: job.source, progress: job.progress, bytesPerSecond: job.progress?.bytesPerSec,
                    isCancelling: isCancelling
                ) {
                    isCancelling = true
                    model.cancel(job)
                }
                DetailSection("Copying to") {
                    ForEach(job.destinations, id: \.self) { DestinationLink(path: $0) }
                }
                DetailSection("Details") {
                    FactGrid {
                        Fact("Started", job.startedAt.formatted(date: .abbreviated, time: .shortened))
                        Fact("Source") {
                            Text(job.source.path)
                                .truncationMode(.middle)
                                .lineLimit(1)
                                .textSelection(.enabled)
                        }
                    }
                }
            }
            .frame(maxWidth: 520, alignment: .leading)
            .padding(24)
            .frame(maxWidth: .infinity)
        }
        .scrollBounceBehavior(.basedOnSize)
        .navigationTitle(job.source.name)
        .navigationSubtitle("Started outside the app")
    }
}
