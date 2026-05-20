import Foundation

enum LayoutChoice: Hashable, Sendable {
    case preset(String)
    case custom
}

/// What the user picks before an ingest.
struct IngestOptions: Hashable, Sendable {
    var destinations: [String] = []
    /// A preset id, or a template when the layout is custom.
    var layout = "date"
    var name = ""
    var eject = false
}

extension IngestOptions {
    init(_ configuration: Configuration, catalog: LayoutCatalog) {
        self.init(
            destinations: configuration.destinations,
            layout: catalog.preset(matching: configuration.layout)?.id ?? configuration.layout,
            eject: configuration.eject)
    }

    /// True when saving these options would change the defaults. The shoot name
    /// is never a default.
    func differs(from other: IngestOptions) -> Bool {
        var unnamed = self
        unnamed.name = other.name
        return unnamed != other
    }

    func usesName(in catalog: LayoutCatalog) -> Bool {
        catalog.template(for: layout).contains("{name}")
    }

    func request(for source: Source, catalog: LayoutCatalog) -> IngestRequest {
        let trimmedName = name.trimmingCharacters(in: .whitespaces)
        return IngestRequest(
            source: source.path, destinations: destinations, layout: layout,
            name: usesName(in: catalog) && !trimmedName.isEmpty ? trimmedName : nil,
            eject: eject && source.isVolume)
    }
}

extension Configuration {
    /// Takes over what can be chosen for each ingest and keeps the rest.
    func adopting(_ options: IngestOptions) -> Configuration {
        var configuration = self
        configuration.destinations = options.destinations
        configuration.layout = options.layout
        configuration.eject = options.eject
        return configuration
    }
}

extension LayoutCatalog {
    static let empty = LayoutCatalog(layouts: [], tokens: [])

    /// The preset a stored layout stands for, whether it was saved by id or
    /// spelled out as a template.
    func preset(matching layout: String) -> Layout? {
        layouts.first { $0.id == layout || $0.template == layout }
    }

    func template(for layout: String) -> String {
        preset(matching: layout)?.template ?? layout
    }
}
