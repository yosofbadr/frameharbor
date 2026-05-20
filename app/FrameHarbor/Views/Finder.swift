import AppKit
import UniformTypeIdentifiers

@MainActor
enum Finder {
    /// Opens a folder in its own window.
    static func open(_ folder: URL) {
        NSWorkspace.shared.open(folder)
    }

    /// Selects a file or folder in its parent's window.
    static func reveal(_ url: URL) {
        NSWorkspace.shared.activateFileViewerSelecting([url])
    }

    static func reveal(_ urls: [URL]) {
        NSWorkspace.shared.activateFileViewerSelecting(urls)
    }

    /// The icon of a folder that may not have been created yet.
    static func icon(forFolder path: String) -> NSImage {
        FileManager.default.fileExists(atPath: path)
            ? NSWorkspace.shared.icon(forFile: path) : NSWorkspace.shared.icon(for: .folder)
    }
}

@MainActor
enum FolderPanel {
    static func choose(title: String, prompt: String, at directory: URL? = nil) -> URL? {
        let panel = NSOpenPanel()
        panel.title = title
        panel.prompt = prompt
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        panel.directoryURL = directory
        return panel.runModal() == .OK ? panel.url : nil
    }
}
