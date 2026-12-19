import AppModels
import SwiftUI

enum Navigation {
    static let settingsID = "settings"
}

@main
struct AiSwapApp: App {
    private let model = AppModel.makeLive()

    var body: some Scene {
        MenuBarExtra {
            PopoverView(model: model)
        } label: {
            MenuBarLabel(model: model)
        }
        .menuBarExtraStyle(.window)

        Window("AI Swap Settings", id: Navigation.settingsID) {
            SettingsView(model: model)
        }
        .windowResizability(.contentMinSize)
        .defaultLaunchBehavior(.suppressed)
        .commands {
            CommandGroup(replacing: .appSettings) {
                SettingsOpenerButton()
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
