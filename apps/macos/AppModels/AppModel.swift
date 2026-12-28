import AppKit
import Foundation
import HeadroomCore
import HeadroomKit
import Observation

@Observable
@MainActor
public final class AppModel {
    public private(set) var snapshot: DashboardSnapshot
    public private(set) var isRefreshing = false
    public private(set) var isSwitching = false
    public private(set) var lastBannerMessage: String?
    public private(set) var lastErrorMessage: String?
    public private(set) var lastImportReport: ImportReport?
    public private(set) var pendingForceQuit: PendingForceQuit?

    public private(set) var isPopoverOpen = false
    public let isDevBuild: Bool

    let core: HeadroomCoreProtocol?
    let loginItem: LoginItemControlling
    let terminal: TerminalLaunching
    var pollTask: Task<Void, Never>?
    var popoverPollTask: Task<Void, Never>?
    var settingsSaveTask: Task<Void, Never>?
    var settingsGeneration: UInt64 = 0
    var messageAutoHideTask: Task<Void, Never>?
    var pendingRefresh: (provider: Provider?, force: Bool, maxAgeSeconds: UInt32?)?
    var isSleeping = false
    var sleepObserver: NSObjectProtocol?
    var wakeObserver: NSObjectProtocol?

    public init(
        core: HeadroomCoreProtocol?,
        loginItem: LoginItemControlling = ServiceManagementLoginItem(),
        terminal: TerminalLaunching = DefaultTerminalLauncher(),
        isDevBuild: Bool = false,
        startBackgroundTasks: Bool = true
    ) {
        self.core = core
        self.loginItem = loginItem
        self.terminal = terminal
        self.isDevBuild = isDevBuild
        self.snapshot = Self.emptySnapshot()

        if startBackgroundTasks {
            installSleepWakeObservers()
            startPollingLoop()
            Task {
                await reloadDashboardAsync()
                await refreshUsage(force: false)
            }
        } else if let initial = try? core?.dashboard() {
            self.snapshot = initial
        }
    }

    public static func makeLive() -> AppModel {
        let isDev = isCurrentProcessDevBuild
        let dataDir = resolveDataDirectory()
        if isDev {
            DisabledLoginItem.ensureUnregistered()
            let prodDir = resolveProductionDataDirectory()
            if dataDir != prodDir {
                syncProdSettingsToDev(prodDataDir: prodDir, devDataDir: dataDir)
            }
        }
        let loginController: LoginItemControlling =
            isDev ? DisabledLoginItem() : ServiceManagementLoginItem()
        do {
            let core = try HeadroomCore.open(dataDir: dataDir)
            return AppModel(core: core, loginItem: loginController, isDevBuild: isDev)
        } catch {
            let model = AppModel(
                core: nil,
                loginItem: loginController,
                isDevBuild: isDev,
                startBackgroundTasks: false
            )
            model.lastErrorMessage = "Failed to initialize core: \(error.localizedDescription)"
            return model
        }
    }

    public static func resolveDataDirectory() -> String {
        if let overrideDir = ProcessInfo.processInfo.environment["HEADROOM_DATA_DIR"],
            !overrideDir.isEmpty
        {
            return overrideDir
        }
        let folder =
            (Bundle.main.object(forInfoDictionaryKey: "HeadroomDataFolder") as? String)
            .flatMap { $0.isEmpty ? nil : $0 } ?? "Headroom"
        let appSupport = FileManager.default.urls(
            for: .applicationSupportDirectory,
            in: .userDomainMask
        ).first!
        return appSupport.appendingPathComponent(folder, isDirectory: true).path
    }

    public static func emptySnapshot() -> DashboardSnapshot {
        let providers: [Provider] = [.claude, .codex, .antigravity, .grokBuild]
        return DashboardSnapshot(
            providers: providers.map {
                ProviderCard(
                    provider: $0,
                    activeAccountId: nil,
                    accounts: [],
                    worstLevel: .unknown,
                    cliAvailable: false,
                    guiAppRunning: false
                )
            },
            worstLevel: .unknown,
            settings: AppSettings(
                pollIntervalMinutes: 5,
                pinnedProviders: [],
                launchAtLogin: false,
                restartIdleRexPanes: true,
                cautionThresholdPercent: 40,
                lowThresholdPercent: 20
            ),
            busyRexPanes: []
        )
    }

    public var hasAnyEnrolledAccounts: Bool {
        snapshot.providers.contains { !$0.accounts.isEmpty }
    }

    public var pinnedMenuBarMeters: [(provider: Provider, text: String, level: UsageLevel)] {
        let pinnedSet = Set(snapshot.settings.pinnedProviders)
        return snapshot.providers.compactMap { card in
            guard pinnedSet.contains(card.provider) else { return nil }
            let active = card.accounts.first(where: \.isActive)
            let text = Presentation.pinnedMeterText(
                provider: card.provider,
                remainingPercent: active?.tightestRemainingPercent
            )
            return (provider: card.provider, text: text, level: card.worstLevel)
        }
    }

    public var pinnedBarMeters: [PinnedBarMeter] {
        pinnedBarMeters(now: Date())
    }

    public func pinnedBarMeters(now: Date) -> [PinnedBarMeter] {
        let pinnedSet = Set(snapshot.settings.pinnedProviders)
        let caution = snapshot.settings.cautionThresholdPercent
        let low = snapshot.settings.lowThresholdPercent
        return snapshot.providers.compactMap { card in
            guard pinnedSet.contains(card.provider) else { return nil }
            let active = card.accounts.first(where: \.isActive)
            return Presentation.pinnedBarMeter(
                provider: card.provider,
                account: active,
                level: card.worstLevel,
                cautionThresholdPercent: caution,
                lowThresholdPercent: low,
                now: now
            )
        }
    }

    public var pinnedMenuBarSummaryText: String? {
        let meters = pinnedMenuBarMeters
        guard !meters.isEmpty else { return nil }
        return meters.map(\.text).joined(separator: " · ")
    }

    public func reloadDashboard() {
        Task { await reloadDashboardAsync() }
    }

    public func reloadDashboardAsync() async {
        guard let core else { return }
        do {
            let loaded = try await Task.detached(priority: .userInitiated) {
                try core.dashboard()
            }.value
            snapshot = loaded
        } catch {
            lastErrorMessage = formatError(error)
        }
    }

    /// Called when the menu bar popover opens: shows cached state immediately, runs a 60s SWR
    /// refresh right away, and keeps refreshing every 60s while the popover remains open.
    public func popoverDidOpen() {
        isPopoverOpen = true
        reloadDashboard()
        markMessagesSeen()

        popoverPollTask?.cancel()
        popoverPollTask = Task { [weak self] in
            guard let self else { return }
            await self.refreshUsage(force: false, maxAgeSeconds: 60)
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(60))
                guard !Task.isCancelled, self.isPopoverOpen else { break }
                if !self.isSleeping {
                    await self.refreshUsage(force: false, maxAgeSeconds: 60)
                }
            }
        }
    }

    /// Called when the menu bar popover closes: stops the 60s open-view cadence and returns to
    /// the background interval configured in Settings.
    public func popoverDidClose() {
        isPopoverOpen = false
        popoverPollTask?.cancel()
        popoverPollTask = nil
    }

    public func refreshUsage(
        provider: Provider? = nil,
        force: Bool = true,
        maxAgeSeconds: UInt32? = nil
    ) async {
        guard let core else { return }
        if isRefreshing {
            let mergedForce = force || (pendingRefresh?.force ?? false)
            let mergedProvider: Provider? =
                (provider == pendingRefresh?.provider) ? provider : nil
            let mergedMaxAge: UInt32?
            if mergedForce {
                mergedMaxAge = nil
            } else if let requested = maxAgeSeconds, let existing = pendingRefresh?.maxAgeSeconds {
                mergedMaxAge = min(requested, existing)
            } else {
                mergedMaxAge = maxAgeSeconds ?? pendingRefresh?.maxAgeSeconds
            }
            pendingRefresh = (
                provider: mergedProvider,
                force: mergedForce,
                maxAgeSeconds: mergedMaxAge
            )
            return
        }
        isRefreshing = true
        lastErrorMessage = nil

        do {
            let updated = try await Task.detached(priority: .utility) {
                if !force, let maxAgeSeconds {
                    return try core.refreshUsageIfStale(
                        providerFilter: provider,
                        maxAgeSeconds: maxAgeSeconds
                    )
                }
                return try core.refreshUsage(providerFilter: provider, force: force)
            }.value
            snapshot = updated
        } catch {
            lastErrorMessage = formatError(error)
        }

        isRefreshing = false
        if let queued = pendingRefresh {
            pendingRefresh = nil
            await refreshUsage(
                provider: queued.provider,
                force: queued.force,
                maxAgeSeconds: queued.maxAgeSeconds
            )
        }
    }

    public func switchAccount(
        provider: Provider,
        accountId: String,
        accountLabel: String,
        forceQuit: Bool = false
    ) async {
        guard let core, !isSwitching else { return }
        isSwitching = true
        lastErrorMessage = nil
        lastBannerMessage = nil
        if forceQuit {
            pendingForceQuit = nil
        }
        defer { isSwitching = false }

        do {
            let outcome = try await Task.detached(priority: .userInitiated) {
                try core.switchAccount(
                    provider: provider,
                    accountQuery: accountId,
                    forceQuitApps: forceQuit
                )
            }.value

            pendingForceQuit = nil
            var parts = [
                "Switched \(Presentation.providerName(provider)) to \(outcome.accountLabel)"
            ]
            if !outcome.restartedGuiApps.isEmpty {
                parts.append("restarted \(outcome.restartedGuiApps.joined(separator: ", "))")
            }
            if !outcome.restartedRexPanes.isEmpty {
                parts.append("restarted \(outcome.restartedRexPanes.count) Rex pane(s)")
            }
            if !outcome.busyRexPanes.isEmpty {
                parts.append("\(outcome.busyRexPanes.count) busy Rex pane(s) left running")
            }
            lastBannerMessage = parts.joined(separator: " · ")
            await reloadDashboardAsync()
            await refreshUsage(provider: provider, force: false)
        } catch let err as CoreError {
            if case .AppQuitTimedOut(let appName, let bundleId) = err {
                pendingForceQuit = PendingForceQuit(
                    provider: provider,
                    action: .switchAccount(accountId: accountId, accountLabel: accountLabel),
                    appName: appName,
                    bundleId: bundleId
                )
            } else {
                lastErrorMessage = formatError(err)
            }
        } catch {
            lastErrorMessage = formatError(error)
        }
    }

    public func confirmForceQuitSwitch() async {
        guard let pending = pendingForceQuit else { return }
        switch pending.action {
        case .switchAccount(let accountId, let accountLabel):
            await switchAccount(
                provider: pending.provider,
                accountId: accountId,
                accountLabel: accountLabel,
                forceQuit: true
            )
        case .addAccount:
            await addAccount(provider: pending.provider, forceQuit: true)
        }
    }

    func setPendingForceQuit(_ pending: PendingForceQuit?) {
        pendingForceQuit = pending
    }

    func setSwitching(_ switching: Bool) {
        isSwitching = switching
    }

    public func dismissForceQuit() {
        pendingForceQuit = nil
    }

    public func dismissMessages() {
        messageAutoHideTask?.cancel()
        messageAutoHideTask = nil
        lastBannerMessage = nil
        lastErrorMessage = nil
    }

    /// Starts (or resets) a 10-second timer to hide any visible warning/banner once the user sees it.
    public func markMessagesSeen() {
        guard lastErrorMessage != nil || lastBannerMessage != nil else { return }
        messageAutoHideTask?.cancel()
        messageAutoHideTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(10))
            guard !Task.isCancelled else { return }
            self?.dismissMessages()
        }
    }

    func setBanner(_ message: String) {
        lastBannerMessage = message
        messageAutoHideTask?.cancel()
    }

    func setError(_ message: String?) {
        lastErrorMessage = message
        messageAutoHideTask?.cancel()
    }

    func setImportReport(_ report: ImportReport) {
        lastImportReport = report
    }

    func setSnapshot(_ updated: DashboardSnapshot) {
        snapshot = updated
    }
}
