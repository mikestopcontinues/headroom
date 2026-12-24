import AppModels
import SwiftUI

enum Navigation {
    static let settingsID = "settings"
}

@main
struct HeadroomApp: App {
    private let model = AppModel.makeLive()
    private let updater = UpdaterController()

    var body: some Scene {
        MenuBarExtra {
            PopoverView(model: model)
        } label: {
            MenuBarLabel(model: model)
        }
        .menuBarExtraStyle(.window)

        Window(
            model.isDevBuild ? "Headroom Dev Settings" : "Headroom Settings",
            id: Navigation.settingsID
        ) {
            SettingsView(model: model, updater: updater)
        }
        .windowResizability(.contentSize)
        .defaultLaunchBehavior(.suppressed)
        .commands {
            CommandGroup(replacing: .appSettings) {
                SettingsOpenerButton()
            }
            if updater.isConfigured {
                CommandGroup(after: .appInfo) {
                    Button("Check for Updates…") {
                        updater.checkForUpdates()
                    }
                    .disabled(!updater.canCheckForUpdates)
                }
            }
        }
    }
}

private struct SettingsOpenerButton: View {
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        Button("Settings…") {
            openWindow(id: Navigation.settingsID)
            NSApp.activate(ignoringOtherApps: true)
        }
        .keyboardShortcut(",")
    }
}
