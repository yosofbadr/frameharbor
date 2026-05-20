import Foundation

/// The `frameharbor://` links other programs use to point at something in the app.
enum DeepLink: Hashable {
    case source(path: String)
    case report(jobID: String)

    static let scheme = "frameharbor"

    init?(_ url: URL) {
        guard url.scheme?.lowercased() == Self.scheme,
            let components = URLComponents(url: url, resolvingAgainstBaseURL: false)
        else { return nil }
        switch components.host {
        case "source":
            guard let path = components.queryItems?.first(where: { $0.name == "path" })?.value,
                path.hasPrefix("/")
            else { return nil }
            self = .source(path: path)
        case "report":
            let jobID = components.path.trimmingCharacters(in: ["/"])
            guard jobID.wholeMatch(of: /\d{8}-\d{6}-[a-z0-9]{4}/) != nil else { return nil }
            self = .report(jobID: jobID)
        default:
            return nil
        }
    }

    var url: URL {
        var components = URLComponents()
        components.scheme = Self.scheme
        switch self {
        case .source(let path):
            components.host = "source"
            components.queryItems = [URLQueryItem(name: "path", value: path)]
        case .report(let jobID):
            components.host = "report"
            components.path = "/" + jobID
        }
        return components.url!
    }
}
