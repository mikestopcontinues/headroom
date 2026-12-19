import AiSwapCore
import AiSwapKit
import Foundation
import ServiceManagement
import UserNotifications

public struct PendingForceQuit: Equatable, Sendable {
    public let provider: Provider
    public let accountId: String
    public let accountLabel: String
    public let appName: String
    public let bundleId: String

    public init(
        provider: Provider,
        accountId: String,
        accountLabel: String,
        appName: String,
        bundleId: String
    ) {
        self.provider = provider
        self.accountId = accountId
        self.accountLabel = accountLabel
        self.appName = appName
        self.bundleId = bundleId
    }
}

public protocol NotificationDispatching: Sendable {
    func requestAuthorizationIfNeeded() async
    func dispatchReserveAlert(_ alert: ReserveAlert) async
}

public protocol LoginItemControlling: Sendable {
    func setEnabled(_ enabled: Bool) throws
}

public protocol TerminalLaunching: Sendable {
    nonisolated func runCommand(_ command: String) throws
}

public struct UserNotificationDispatcher: NotificationDispatching {
    public init() {}

    public func requestAuthorizationIfNeeded() async {
        let center = UNUserNotificationCenter.current()
        _ = try? await center.requestAuthorization(options: [.alert, .sound])
    }

    public func dispatchReserveAlert(_ alert: ReserveAlert) async {
        let content = UNMutableNotificationContent()
        content.title = Presentation.reserveAlertTitle(alert)
        content.body = Presentation.reserveAlertBody(alert)
        content.sound = .default

        let request = UNNotificationRequest(
            identifier: "reserve-\(alert.accountId)-\(alert.resetAtIso ?? "current")",
            content: content,
            trigger: nil
        )
        try? await UNUserNotificationCenter.current().add(request)
    }
}

public struct ServiceManagementLoginItem: LoginItemControlling {
    public init() {}

    public func setEnabled(_ enabled: Bool) throws {
        if enabled {
            try SMAppService.mainApp.register()
        } else {
            try SMAppService.mainApp.unregister()
        }
    }
}

public struct AppleScriptTerminalLauncher: TerminalLaunching {
    public init() {}

    nonisolated public func runCommand(_ command: String) throws {
        let escaped = command.replacingOccurrences(of: "\\", with: "\\\\")
            .replacingOccurrences(of: "\"", with: "\\\"")
        let script = """
            tell application "Terminal"
                activate
                do script "\(escaped)"
            end tell
            """
        let proc = Process()
        let errPipe = Pipe()
        proc.executableURL = URL(fileURLWithPath: "/usr/bin/osascript")
        proc.arguments = ["-e", script]
        proc.standardError = errPipe
        try proc.run()
        proc.waitUntilExit()
        if proc.terminationStatus != 0 {
            let errData = errPipe.fileHandleForReading.readDataToEndOfFile()
            let errText = String(data: errData, encoding: .utf8)?
                .trimmingCharacters(in: .whitespacesAndNewlines)
            throw NSError(
                domain: "dev.aiswap.TerminalLauncher",
                code: Int(proc.terminationStatus),
                userInfo: [
                    NSLocalizedDescriptionKey:
                        errText?.isEmpty == false
                        ? errText!
                        : "Could not open Terminal (exit \(proc.terminationStatus))."
                ]
            )
        }
    }
}
