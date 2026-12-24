import Foundation

/// Keys for what the app remembers by itself. Ingest defaults are not here:
/// they belong to the engine's configuration, which every surface shares.
enum PreferenceKey {
    static let folders = "folders"
    static let selection = "selection"
    static let showsInspector = "showsInspector"
    static let showsReportDetails = "showsReportDetails"
    static let tileWidth = "tileWidth"
    static let showsMenuBarExtra = "showsMenuBarExtra"
    static let notifiesWhenFinished = "notifiesWhenFinished"

    static let defaults: [String: any Sendable] = [
        showsInspector: true,
        showsReportDetails: true,
        tileWidth: TileWidth.standard,
        showsMenuBarExtra: true,
        notifiesWhenFinished: true,
    ]
}

/// The narrowest a tile in the grid may be. Tiles grow from there to fill the row.
enum TileWidth {
    static let standard = 170.0
    static let range = 110.0...420.0

    static func scaled(_ width: Double, by factor: Double) -> Double {
        min(max(width * factor, range.lowerBound), range.upperBound)
    }
}
