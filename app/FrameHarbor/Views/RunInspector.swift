import SwiftUI

/// What the running ingest is doing, in place of the options it was given.
struct RunInspector: View {
    let run: IngestRun

    var body: some View {
        Form {
            Section("Copying to") {
                ForEach(run.destinations, id: \.self) { DestinationLink(path: $0) }
            }
            Section("Files") {
                LabeledContent("Verified") { figure(run.verifiedFiles) }
                LabeledContent("Already there") { figure(run.existingFiles) }
                LabeledContent("Failed") { figure(run.failures.count) }
            }
            if !run.failures.isEmpty {
                Section("Problems") {
                    ForEach(run.failures) { FailureRow(path: $0.path, error: $0.error) }
                }
            }
        }
        .formStyle(.grouped)
    }

    private func figure(_ count: Int) -> some View {
        Text(count.formatted())
            .monospacedDigit()
    }
}

/// A destination folder with a button that opens it.
struct DestinationLink: View {
    let path: String
    var detail: String?

    var body: some View {
        HStack(spacing: 8) {
            Image(nsImage: Finder.icon(forFolder: path))
                .resizable()
                .frame(width: 28, height: 28)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 1) {
                Text(URL(filePath: path).lastPathComponent)
                Text(detail ?? path)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .truncationMode(.middle)
            }
            .lineLimit(1)
            Spacer(minLength: 0)
            Button("Show in Finder", systemImage: "magnifyingglass.circle.fill") {
                Finder.open(URL(filePath: path, directoryHint: .isDirectory))
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.borderless)
            .help("Show in Finder")
        }
        .help(path)
    }
}

struct FailureRow: View {
    let path: String
    let error: String

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text((path as NSString).lastPathComponent)
            Text(error)
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .help(path)
    }
}
