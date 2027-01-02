import Combine
import Foundation
import Observation
import Sparkle

@MainActor
@Observable
final class UpdateController {
    private(set) var canCheckForUpdates = false

    private let updaterController: SPUStandardUpdaterController
    @ObservationIgnored private var cancellable: AnyCancellable?

    init(environment: [String: String] = ProcessInfo.processInfo.environment) {
        let shouldStart = Self.shouldStartUpdater(environment: environment)
        updaterController = SPUStandardUpdaterController(
            startingUpdater: shouldStart,
            updaterDelegate: nil,
            userDriverDelegate: nil
        )
        canCheckForUpdates = updaterController.updater.canCheckForUpdates
        cancellable = updaterController.updater
            .publisher(for: \.canCheckForUpdates)
            .receive(on: DispatchQueue.main)
            .sink { [weak self] canCheck in
                MainActor.assumeIsolated {
                    self?.canCheckForUpdates = canCheck
                }
            }
    }

    func checkForUpdates() {
        updaterController.checkForUpdates(nil)
    }

    private static func shouldStartUpdater(environment: [String: String]) -> Bool {
        if environment["XCTestConfigurationFilePath"] != nil { return false }
        if environment["XCODE_RUNNING_FOR_PREVIEWS"] == "1" { return false }
        return true
    }
}
