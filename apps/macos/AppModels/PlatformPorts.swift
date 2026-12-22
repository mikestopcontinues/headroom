import AiSwapCore
import AiSwapKit
import AppKit
import Foundation
import ServiceManagement
import UniformTypeIdentifiers
import UserNotifications

public enum PendingForceQuitAction: Equatable, Sendable {
    case switchAccount(accountId: String, accountLabel: String)
    case addAccount
}

public struct PendingForceQuit: Equatable, Sendable {
    public let provider: Provider
    public let action: PendingForceQuitAction
    public let appName: String
    public let bundleId: String

    public var actionDescription: String {
        switch action {
        case .switchAccount(_, let accountLabel):
            return "Switch to '\(accountLabel)'"
        case .addAccount:
            return "Adding a new \(Presentation.providerName(provider)) account"
        }
    }

    public init(
        provider: Provider,
        action: PendingForceQuitAction,
        appName: String,
        bundleId: String
    ) {
        self.provider = provider
        self.action = action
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
    nonisolated func runCommand(_ command: String, title: String) throws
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

/// Launches commands in the user's default terminal app:
/// - Prefers Rex (`rex run`) whenever Rex is installed on this Mac (and focuses Rex.app).
/// - Otherwise resolves macOS's default `public.unix-executable` terminal app (e.g., Ghostty,
///   iTerm2, Warp, WezTerm, or Apple Terminal) and launches a self-cleaning temp script.
public struct DefaultTerminalLauncher: TerminalLaunching {
    public init() {}

    nonisolated public func runCommand(_ command: String, title: String) throws {
        if let rexBin = Self.resolveBinary("rex"),
            Self.tryLaunchInRex(
                rexBin: rexBin,
                command: command,
                title: title
            )
        {
            return
        }
        try Self.launchInSystemDefaultTerminal(command: command)
    }

    nonisolated private static func resolveBinary(_ name: String) -> String? {
        let fm = FileManager.default
        if let pathEnv = ProcessInfo.processInfo.environment["PATH"] {
            for dir in pathEnv.split(separator: ":") {
                let candidate = URL(fileURLWithPath: String(dir)).appendingPathComponent(name).path
                if fm.isExecutableFile(atPath: candidate) {
                    return candidate
                }
            }
        }
        let home = fm.homeDirectoryForCurrentUser.path
        for dir in ["/opt/homebrew/bin", "/usr/local/bin", "\(home)/.local/bin"] {
            let candidate = "\(dir)/\(name)"
            if fm.isExecutableFile(atPath: candidate) {
                return candidate
            }
        }
        return nil
    }

    nonisolated private static func tryLaunchInRex(
        rexBin: String,
        command: String,
        title: String
    ) -> Bool {
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: rexBin)
        proc.arguments = [
            "run",
            "--label", title,
            "--",
            "/bin/zsh", "-lc", command,
        ]
        proc.standardOutput = FileHandle.nullDevice
        proc.standardError = FileHandle.nullDevice
        do {
            try proc.run()
            proc.waitUntilExit()
        } catch {
            return false
        }
        guard proc.terminationStatus == 0 else {
            return false
        }

        if FileManager.default.fileExists(atPath: "/Applications/Rex.app") {
            let openProc = Process()
            openProc.executableURL = URL(fileURLWithPath: "/usr/bin/open")
            openProc.arguments = ["-a", "/Applications/Rex.app"]
            try? openProc.run()
        }
        return true
    }

    nonisolated private static func launchInSystemDefaultTerminal(command: String) throws {
        let fm = FileManager.default
        let scriptURL = fm.temporaryDirectory
            .appendingPathComponent("ai-swap-add-\(UUID().uuidString).command")
        let body = """
            #!/bin/zsh -l
            rm -f "\(scriptURL.path)"
            \(command)
            """
        try body.write(to: scriptURL, atomically: true, encoding: .utf8)
        try fm.setAttributes([.posixPermissions: 0o700], ofItemAtPath: scriptURL.path)

        let terminalPath =
            NSWorkspace.shared.urlForApplication(toOpen: .unixExecutable)?.path
            ?? "/System/Applications/Utilities/Terminal.app"

        let openProc = Process()
        let errPipe = Pipe()
        openProc.executableURL = URL(fileURLWithPath: "/usr/bin/open")
        openProc.arguments = ["-a", terminalPath, scriptURL.path]
        openProc.standardError = errPipe
        try openProc.run()
        openProc.waitUntilExit()
        if openProc.terminationStatus != 0 {
            let errData = errPipe.fileHandleForReading.readDataToEndOfFile()
            let errText = String(data: errData, encoding: .utf8)?
                .trimmingCharacters(in: .whitespacesAndNewlines)
            throw NSError(
                domain: "dev.aiswap.TerminalLauncher",
                code: Int(openProc.terminationStatus),
                userInfo: [
                    NSLocalizedDescriptionKey:
                        errText?.isEmpty == false
                        ? errText!
                        : "Could not open terminal (exit \(openProc.terminationStatus))."
                ]
            )
        }
    }
}
