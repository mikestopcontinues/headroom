import Combine
import Foundation
import Observation
import Sparkle

/// Wraps Sparkle 2 (`SPUStandardUpdaterController`) cleanly so signed Release builds
/// with an EdDSA public key support automatic updates, while Debug and unsigned local
/// contributor builds stay quiet with zero updater errors.
@Observable
@MainActor
final class UpdaterController {
    let isConfigured: Bool
    private(set) var canCheckForUpdates = false
    var automaticallyChecksForUpdates: Bool {
        didSet {
            spuController?.updater.automaticallyChecksForUpdates = automaticallyChecksForUpdates
        }
    }

    private let spuController: SPUStandardUpdaterController?
    private var cancellable: AnyCancellable?

    private static func isSparkleEnabled() -> Bool {
        #if DEBUG
            return false
        #else
            let rawKey =
                (Bundle.main.object(forInfoDictionaryKey: "SUPublicEDKey") as? String)?
                .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            return !rawKey.isEmpty
        #endif
    }

    init() {
        let hasPublicKey = Self.isSparkleEnabled()
        self.isConfigured = hasPublicKey
        if hasPublicKey {
            let controller = SPUStandardUpdaterController(
                startingUpdater: true,
                updaterDelegate: nil,
                userDriverDelegate: nil
            )
            self.spuController = controller
            self.automaticallyChecksForUpdates = controller.updater.automaticallyChecksForUpdates
            self.canCheckForUpdates = controller.updater.canCheckForUpdates
            self.cancellable = controller.updater.publisher(for: \.canCheckForUpdates)
                .receive(on: RunLoop.main)
                .sink { [weak self] allowed in
                    self?.canCheckForUpdates = allowed
                }
        } else {
            self.spuController = nil
            self.automaticallyChecksForUpdates = false
            self.canCheckForUpdates = false
        }
    }

    func checkForUpdates() {
        spuController?.checkForUpdates(nil)
    }

    var versionDisplayString: String {
        let short =
            Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
            ?? "0.1.0"
        let build = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "1"
        return "Version \(short) (\(build))"
    }
}
