import AppKit
import Foundation
import HeadroomCore
import HeadroomKit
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

/// Login-item controller for Headroom Dev builds: guarantees the dev app can
/// never register itself as a macOS login item.
public struct DisabledLoginItem: LoginItemControlling {
    public init() {}

    public func setEnabled(_ enabled: Bool) throws {
        if !enabled {
            try? SMAppService.mainApp.unregister()
        }
    }

    public static func ensureUnregistered() {
        if SMAppService.mainApp.status == .enabled {
            try? SMAppService.mainApp.unregister()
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
        let extraDirs = [
            "\(home)/.local/bin",
            "\(home)/Library/Application Support/com.superlogical.rex/RexServer/Versions/Current/Rex Server.app/Contents/MacOS",
            "/Applications/Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS",
            "/opt/homebrew/bin",
            "/usr/local/bin",
        ]
        for dir in extraDirs {
            let candidate = "\(dir)/\(name)"
            if fm.isExecutableFile(atPath: candidate) {
                return candidate
            }
        }
        return nil
    }

    nonisolated private static func resolveActiveRexSessionID(rexBin: String) -> String? {
        // 1. Prefer the connected macOS Rex app's active session list.
        if let clientData = runCapture(executable: rexBin, arguments: ["client", "ls", "--json"]),
            let root = try? JSONSerialization.jsonObject(with: clientData) as? [String: Any],
            let clients = root["clients"] as? [[String: Any]]
        {
            for client in clients {
                let info = client["info"] as? [String: Any]
                if (info?["kind"] as? String) == "app",
                    let sessionIDs = client["session_ids"] as? [String],
                    let first = sessionIDs.first, !first.isEmpty
                {
                    return first
                }
            }
        }

        // 2. Fall back to the first session from `rex ls --json`.
        if let sessionsData = runCapture(executable: rexBin, arguments: ["ls", "--json"]),
            let root = try? JSONSerialization.jsonObject(with: sessionsData) as? [String: Any],
            let sessions = root["sessions"] as? [[String: Any]],
            let first = sessions.first?["session_id"] as? String, !first.isEmpty
        {
            return first
        }
        return nil
    }

    nonisolated private static func runCapture(executable: String, arguments: [String]) -> Data? {
        let proc = Process()
        let outPipe = Pipe()
        proc.executableURL = URL(fileURLWithPath: executable)
        proc.arguments = arguments
        proc.standardOutput = outPipe
        proc.standardError = FileHandle.nullDevice
        do {
            try proc.run()
            let data = outPipe.fileHandleForReading.readDataToEndOfFile()
            proc.waitUntilExit()
            return proc.terminationStatus == 0 ? data : nil
        } catch {
            return nil
        }
    }

    nonisolated private static func tryLaunchInRex(
        rexBin: String,
        command: String,
        title: String
    ) -> Bool {
        var args = ["run"]
        if let sessionID = resolveActiveRexSessionID(rexBin: rexBin) {
            args.append(contentsOf: ["-s", sessionID])
        }
        args.append(contentsOf: [
            "--label", title,
            "--",
            "/bin/zsh", "-lc", command,
        ])

        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: rexBin)
        proc.arguments = args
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
            .appendingPathComponent("headroom-add-\(UUID().uuidString).command")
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
                domain: "dev.headroom.TerminalLauncher",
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
