import SwiftUI

/// The destination rows shared by the ingest options and the settings window.
struct DestinationSection: View {
    @Binding var destinations: [String]
    var plan: Plan?

    var body: some View {
        Section("Destinations") {
            ForEach(Array(destinations.enumerated()), id: \.offset) { index, path in
                DestinationRow(
                    path: path, problems: plan?.problems(at: path) ?? [],
                    change: { if let folder = choose(from: path) { destinations[index] = folder } },
                    remove: { destinations.remove(at: index) })
            }
            if destinations.count < 2 {
                Button(
                    destinations.isEmpty ? "Choose Destination…" : "Add Backup Destination…",
                    systemImage: "plus"
                ) {
                    if let folder = choose(from: destinations.last) { destinations.append(folder) }
                }
                .buttonStyle(.borderless)
            }
        }
    }

    private func choose(from path: String?) -> String? {
        FolderPanel.choose(
            title: "Choose Destination", prompt: "Choose",
            at: path.map { URL(filePath: $0, directoryHint: .isDirectory) })?
            .path(percentEncoded: false)
            .replacing(/(.)\/$/) { $0.1 }
    }
}

private struct DestinationRow: View {
    let path: String
    let problems: [Problem]
    let change: () -> Void
    let remove: () -> Void
    @State private var volume: Volume?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Image(nsImage: Finder.icon(forFolder: path))
                    .resizable()
                    .frame(width: 28, height: 28)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 1) {
                    Text(URL(filePath: path).lastPathComponent)
                        .truncationMode(.middle)
                    Text(volume?.summary ?? " ")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
                .lineLimit(1)
                Spacer(minLength: 0)
                Menu("Destination actions", systemImage: "ellipsis") {
                    Button("Change…", systemImage: "folder", action: change)
                    Button("Show in Finder", systemImage: "magnifyingglass") {
                        Finder.open(URL(filePath: path, directoryHint: .isDirectory))
                    }
                    .disabled(!FileManager.default.fileExists(atPath: path))
                    Divider()
                    Button("Remove", systemImage: "minus.circle", action: remove)
                }
                .labelStyle(.iconOnly)
                .menuStyle(.button)
                .buttonStyle(.borderless)
                .menuIndicator(.hidden)
                .fixedSize()
                .help("Change or remove this destination")
            }
            ForEach(problems, id: \.self) { ProblemLabel(message: $0.message) }
        }
        .help(path)
        .task(id: path) { volume = await Volume.containing(path) }
    }
}

/// The volume a folder is on, or would be on once it exists.
struct Volume: Hashable, Sendable {
    var name: String
    var freeBytes: Int64?

    var summary: String {
        [name, freeBytes.map { "\($0.fileSize) free" }].compactMap(\.self).joined(separator: " · ")
    }

    @concurrent
    static func containing(_ path: String) async -> Volume? {
        var folder = URL(filePath: path, directoryHint: .isDirectory)
        while !FileManager.default.fileExists(atPath: folder.path), folder.path != "/" {
            folder.deleteLastPathComponent()
        }
        let keys: Set<URLResourceKey> = [.volumeLocalizedNameKey, .volumeAvailableCapacityKey]
        guard let values = try? folder.resourceValues(forKeys: keys) else { return nil }
        return Volume(
            name: values.volumeLocalizedName ?? name(of: path),
            freeBytes: values.volumeAvailableCapacity.map(Int64.init))
    }

    /// A short name for a destination that needs no disk access.
    static func name(of path: String) -> String {
        let parts = path.split(separator: "/")
        return String(parts.first == "Volumes" && parts.count > 1 ? parts[1] : parts.last ?? "/")
    }
}
