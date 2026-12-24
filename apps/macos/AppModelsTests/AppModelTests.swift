import AppModels
import Foundation
import HeadroomCore
import Testing

private final class FakeCore: HeadroomCoreProtocol, @unchecked Sendable {
    var currentSettings = AppSettings(
        pollIntervalMinutes: 5,
        pinnedProviders: [],
        launchAtLogin: false,
        restartIdleRexPanes: true
    )
    var failGracefulQuit = false
    var lastForceQuitArg: Bool?
    var deletedAccounts: [(Provider, String)] = []
    var pendingAlerts: [ReserveAlert] = []

    func dashboard() throws -> DashboardSnapshot {
        let acct = AccountView(
            id: "claude-personal",
            provider: .claude,
            label: "Personal",
            email: "me@example.com",
            planName: "Max",
            reserveFloorPercent: 20,
            manualResetAtIso: nil,
            isActive: true,
            capturedAtIso: "2026-12-19T12:00:00Z",
            lastUsedAtIso: "2026-12-19T12:00:00Z",
            usage: UsageSnapshot(
                status: .ok,
                windows: [],
                tightestRemainingPercent: 78.0,
                nextResetAtIso: "2026-12-20T00:00:00Z",
                fetchedAtIso: "2026-12-19T12:00:00Z",
                planName: "Max",
                errorMessage: nil,
                backoffUntilIso: nil,
                availableResetsCount: 3,
                resetCredits: []
            ),
            reserveHealth: .healthy,
            tightestRemainingPercent: 78.0,
            nextResetAtIso: "2026-12-20T00:00:00Z"
        )
        let alerts = pendingAlerts
        pendingAlerts = []
        return DashboardSnapshot(
            providers: [
                ProviderCard(
                    provider: .claude,
                    activeAccountId: acct.id,
                    accounts: [acct],
                    worstHealth: .healthy,
                    cliAvailable: true,
                    guiAppRunning: true
                )
            ],
            worstHealth: .healthy,
            settings: currentSettings,
            busyRexPanes: [],
            pendingAlerts: alerts
        )
    }

    func refreshUsage(providerFilter: Provider?, force: Bool) throws -> DashboardSnapshot {
        try dashboard()
    }

    func refreshUsageIfStale(
        providerFilter: Provider?,
        maxAgeSeconds: UInt32
    ) throws -> DashboardSnapshot {
        try dashboard()
    }

    func captureCurrentAccount(
        provider: Provider,
        label: String,
        reserveFloorPercent: UInt8
    ) throws -> AccountView {
        try dashboard().providers[0].accounts[0]
    }

    func switchAccount(
        provider: Provider,
        accountQuery: String,
        forceQuitApps: Bool
    ) throws -> SwitchOutcome {
        lastForceQuitArg = forceQuitApps
        if failGracefulQuit && !forceQuitApps {
            throw CoreError.AppQuitTimedOut(
                appName: "Claude",
                bundleId: "com.anthropic.claudefordesktop"
            )
        }
        return SwitchOutcome(
            provider: provider,
            accountId: accountQuery,
            accountLabel: "Work",
            restartedGuiApps: ["Claude"],
            restartedRexPanes: [],
            busyRexPanes: [],
            warnings: []
        )
    }

    func discoverRexPanes(provider: Provider?) throws -> [RexPaneInfo] { [] }
    func restartRexPane(sessionId: String, blockId: String) throws {}
    func setReserveFloor(
        provider: Provider,
        accountId: String,
        floorPercent: UInt8
    ) throws -> AccountView {
        try dashboard().providers[0].accounts[0]
    }
    func setManualResetDate(
        provider: Provider,
        accountId: String,
        resetAtIso: String?
    ) throws -> AccountView {
        try dashboard().providers[0].accounts[0]
    }
    func renameAccount(
        provider: Provider,
        accountId: String,
        newLabel: String
    ) throws -> AccountView {
        try dashboard().providers[0].accounts[0]
    }
    func deleteAccount(provider: Provider, accountId: String) throws {
        deletedAccounts.append((provider, accountId))
    }
    func updateSettings(settings: AppSettings) throws -> AppSettings {
        currentSettings = settings
        return settings
    }
    func importExistingSwitchers() throws -> ImportReport {
        ImportReport(
            claudeCliImported: 2,
            claudeDesktopImported: 2,
            codexImported: 1,
            antigravityImported: 1,
            grokBuildImported: 1,
            skippedExisting: 0,
            warnings: []
        )
    }
    func cliLoginCommand(provider: Provider) -> String { "claude auth login" }
    func prepareAddAccount(provider: Provider, forceQuitApps: Bool) throws -> AddAccountPrep {
        lastForceQuitArg = forceQuitApps
        if failGracefulQuit && !forceQuitApps {
            throw CoreError.AppQuitTimedOut(
                appName: "Claude",
                bundleId: "com.anthropic.claudefordesktop"
            )
        }
        return AddAccountPrep(
            provider: provider,
            parkedAccountLabel: "Personal",
            guiAppWasRunning: true,
            loginCommand: "claude auth login",
            finalizeCommand: "claude auth login && headroom capture claude"
        )
    }
    func relaunchProviderApp(provider: Provider) throws {}
    func redeemRateLimitReset(
        provider: Provider,
        accountQuery: String,
        creditId: String?
    ) throws -> ResetOutcome {
        ResetOutcome(
            provider: provider,
            accountId: accountQuery,
            accountLabel: "Personal",
            code: "reset",
            message: "Reset applied",
            remainingResetsCount: 2
        )
    }
}

private final class FakeNotifications: NotificationDispatching, @unchecked Sendable {
    var dispatched: [ReserveAlert] = []
    func requestAuthorizationIfNeeded() async {}
    func dispatchReserveAlert(_ alert: ReserveAlert) async {
        dispatched.append(alert)
    }
}

private final class FakeLoginItem: LoginItemControlling, @unchecked Sendable {
    var lastValue: Bool?
    func setEnabled(_ enabled: Bool) throws {
        lastValue = enabled
    }
}

@MainActor
@Test func quitTimeoutStagesForceQuitAndConfirmRetriesWithForceFlag() async {
    let core = FakeCore()
    core.failGracefulQuit = true
    let model = AppModel(
        core: core,
        notifications: FakeNotifications(),
        loginItem: FakeLoginItem(),
        startBackgroundTasks: false
    )

    await model.switchAccount(provider: .claude, accountId: "claude-work", accountLabel: "Work")
    #expect(model.pendingForceQuit?.appName == "Claude")
    #expect(core.lastForceQuitArg == false)

    await model.confirmForceQuitSwitch()
    #expect(model.pendingForceQuit == nil)
    #expect(core.lastForceQuitArg == true)
    #expect(model.lastBannerMessage?.contains("Switched Claude to Work") == true)
}

@MainActor
@Test func refreshDispatchesReserveAlertsAndAllowsPinningAllProviders() async {
    let core = FakeCore()
    let notifications = FakeNotifications()
    let login = FakeLoginItem()
    let model = AppModel(
        core: core,
        notifications: notifications,
        loginItem: login,
        startBackgroundTasks: false
    )
    core.pendingAlerts = [
        ReserveAlert(
            provider: .claude,
            accountId: "claude-personal",
            accountLabel: "Personal",
            remainingPercent: 18.0,
            reserveFloorPercent: 20,
            resetAtIso: "2026-12-20T00:00:00Z",
            fallbackAccountId: "claude-work",
            fallbackAccountLabel: "Work"
        )
    ]

    await model.refreshUsage(force: true)
    #expect(notifications.dispatched.count == 1)

    model.togglePinnedProvider(.claude)
    model.togglePinnedProvider(.codex)
    model.togglePinnedProvider(.antigravity)
    model.togglePinnedProvider(.grokBuild)
    #expect(model.snapshot.settings.pinnedProviders.count == 4)
    #expect(model.pinnedMenuBarSummaryText == "C 78%")

    model.setLaunchAtLogin(true)
    #expect(login.lastValue == true)
    #expect(model.snapshot.settings.launchAtLogin == true)
}

@MainActor
@Test func devBuildNeverInstallsLoginItemOrDeletesProdSlots() {
    let core = FakeCore()
    let login = FakeLoginItem()
    let model = AppModel(
        core: core,
        notifications: FakeNotifications(),
        loginItem: login,
        isDevBuild: true,
        startBackgroundTasks: false
    )

    model.setLaunchAtLogin(true)
    #expect(login.lastValue == nil)
    #expect(model.snapshot.settings.launchAtLogin == false)

    model.deleteAccount(provider: .claude, accountId: "claude-personal")
    #expect(core.deletedAccounts.isEmpty)
}

@MainActor
@Test func syncProdSettingsToDevCopiesSettingsStateAndVaultAndForcesLaunchAtLoginFalse() throws {
    let fm = FileManager.default
    let root = fm.temporaryDirectory.appendingPathComponent(
        "headroom-dev-sync-\(UUID().uuidString)",
        isDirectory: true
    )
    defer { try? fm.removeItem(at: root) }

    let prodDir = root.appendingPathComponent("Headroom", isDirectory: true)
    let devDir = root.appendingPathComponent("Headroom Dev", isDirectory: true)
    let prodVaultSlot = prodDir.appendingPathComponent("vault/claude/slot-1", isDirectory: true)
    try fm.createDirectory(at: prodVaultSlot, withIntermediateDirectories: true)

    let prodJSON: [String: Any] = [
        "poll_interval_minutes": 10,
        "pinned_providers": ["claude", "codex", "grok_build"],
        "launch_at_login": true,
        "restart_idle_rex_panes": false,
    ]
    let prodData = try JSONSerialization.data(withJSONObject: prodJSON)
    try prodData.write(to: prodDir.appendingPathComponent("settings.json"))

    let statePayload = Data("{\"schema_version\":1,\"accounts\":[{\"id\":\"slot-1\"}]}".utf8)
    try statePayload.write(to: prodDir.appendingPathComponent("state.json"))
    try Data("session".utf8).write(to: prodVaultSlot.appendingPathComponent("meta.json"))

    AppModel.syncProdSettingsToDev(prodDataDir: prodDir.path, devDataDir: devDir.path)

    let syncedData = try Data(contentsOf: devDir.appendingPathComponent("settings.json"))
    let synced = try #require(
        try JSONSerialization.jsonObject(with: syncedData) as? [String: Any]
    )
    #expect((synced["poll_interval_minutes"] as? Int) == 10)
    #expect((synced["pinned_providers"] as? [String]) == ["claude", "codex", "grok_build"])
    #expect((synced["restart_idle_rex_panes"] as? Bool) == false)
    #expect((synced["launch_at_login"] as? Bool) == false)

    let syncedState = try Data(contentsOf: devDir.appendingPathComponent("state.json"))
    #expect(syncedState == statePayload)
    let syncedVaultFile = devDir.appendingPathComponent("vault/claude/slot-1/meta.json")
    #expect(try Data(contentsOf: syncedVaultFile) == Data("session".utf8))
}
