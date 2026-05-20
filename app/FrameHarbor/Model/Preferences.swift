import Foundation

/// Keys for what the app remembers by itself. Ingest defaults are not here:
/// they belong to the engine's configuration, which every surface shares.
enum PreferenceKey {
    static let folders = "folders"
    static let selection = "selection"
    static let showsInspector = "showsInspector"
    static let thumbnailSize = "thumbnailSize"
    static let showsMenuBarExtra = "showsMenuBarExtra"
    static let notifiesWhenFinished = "notifiesWhenFinished"

    static let defaults: [String: any Sendable] = [
        showsInspector: true,
        thumbnailSize: 132.0,
        showsMenuBarExtra: true,
        notifiesWhenFinished: true,
    ]
}
