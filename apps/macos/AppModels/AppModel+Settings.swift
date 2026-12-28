import AppKit
import Foundation
import HeadroomCore
import HeadroomKit

extension AppModel {
    public static var isCurrentProcessDevBuild: Bool {
        #if DEBUG
            return true
        #else
            return Bundle.main.bundleIdentifier == "dev.headroom.Headroom.Development"
        #endif
    }

    public static func resolveProductionDataDirectory() -> String {
        let appSupport = FileManager.default.urls(
            for: .applicationSupportDirectory,
            in: .userDomainMask
        ).first!
        return appSupport.appendingPathComponent("Headroom", isDirectory: true).path
    }

    /// Copies production `settings.json` (forcing `launch_at_login` to `false`), `state.json`,
    /// and `vault/` into the dev data directory on every launch so Headroom Dev mirrors prod
    /// accounts and preferences without ever registering as a login item.
    public static func syncProdSettingsToDev(prodDataDir: String, devDataDir: String) {
        let fm = FileManager.default
        let prodDirURL = URL(fileURLWithPath: prodDataDir, isDirectory: true)
        let devDirURL = URL(fileURLWithPath: devDataDir, isDirectory: true)
        try? fm.createDirectory(at: devDirURL, withIntermediateDirectories: true)

        let prodSettingsURL = prodDirURL.appendingPathComponent("settings.json")
        if let data = try? Data(contentsOf: prodSettingsURL),
            var json = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        {
            json["launch_at_login"] = false
            if let sanitized = try? JSONSerialization.data(
                withJSONObject: json,
                options: [.prettyPrinted, .sortedKeys]
            ) {
                try? sanitized.write(
                    to: devDirURL.appendingPathComponent("settings.json"),
                    options: .atomic
                )
            }
        }

        let prodStateURL = prodDirURL.appendingPathComponent("state.json")
        if let stateData = try? Data(contentsOf: prodStateURL) {
            try? stateData.write(
                to: devDirURL.appendingPathComponent("state.json"),
                options: .atomic
            )
        }

        let prodVaultURL = prodDirURL.appendingPathComponent("vault", isDirectory: true)
        if fm.fileExists(atPath: prodVaultURL.path) {
            let devVaultURL = devDirURL.appendingPathComponent("vault", isDirectory: true)
            let stagingURL = devDirURL.appendingPathComponent(
                ".vault-sync-\(UUID().uuidString)",
                isDirectory: true
            )
            defer { try? fm.removeItem(at: stagingURL) }
            do {
                try fm.copyItem(at: prodVaultURL, to: stagingURL)
                try? fm.setAttributes([.posixPermissions: 0o700], ofItemAtPath: stagingURL.path)
                if fm.fileExists(atPath: devVaultURL.path) {
                    _ = try fm.replaceItemAt(devVaultURL, withItemAt: stagingURL)
                } else {
                    try fm.moveItem(at: stagingURL, to: devVaultURL)
                }
            } catch {
                // Best-effort mirror; keep running with existing dev vault if copy fails.
            }
        }
    }

    public func captureCurrent(provider: Provider, label: String) async {
        guard let core else { return }
        setError(nil)
        do {
            let captured = try await Task.detached(priority: .userInitiated) {
                try core.captureCurrentAccount(provider: provider, label: label)
            }.value
            setBanner("Saved \(Presentation.providerName(provider)) account '\(captured.label)'")
            await reloadDashboardAsync()
            await refreshUsage(provider: provider, force: true)
        } catch {
            setError(formatError(error))
        }
    }

    public func setManualResetDate(provider: Provider, accountId: String, dateIso: String?) {
        guard let core else { return }
        Task {
            do {
                _ = try await Task.detached(priority: .userInitiated) {
                    try core.setManualResetDate(
                        provider: provider,
                        accountId: accountId,
                        resetAtIso: dateIso
                    )
                }.value
                await reloadDashboardAsync()
            } catch {
                setError(formatError(error))
            }
        }
    }

    public func renameAccount(provider: Provider, accountId: String, newLabel: String) {
        guard let core else { return }
        Task {
            do {
                _ = try await Task.detached(priority: .userInitiated) {
                    try core.renameAccount(
                        provider: provider,
                        accountId: accountId,
                        newLabel: newLabel
                    )
                }.value
                await reloadDashboardAsync()
            } catch {
                setError(formatError(error))
            }
        }
    }

    public func deleteAccount(provider: Provider, accountId: String) {
        guard !isDevBuild else {
            setBanner(
                "Account deletion is disabled in Headroom Dev to protect production Keychain slots."
            )
            return
        }
        guard let core else { return }
        Task {
            do {
                try await Task.detached(priority: .userInitiated) {
                    try core.deleteAccount(provider: provider, accountId: accountId)
                }.value
                await reloadDashboardAsync()
            } catch {
                setError(formatError(error))
            }
        }
    }

    public func restartRexPane(_ pane: RexPaneInfo) async {
        guard let core else { return }
        setError(nil)
        do {
            try await Task.detached(priority: .userInitiated) {
                try core.restartRexPane(sessionId: pane.sessionId, blockId: pane.blockId)
            }.value
            setBanner("Restarted \(pane.cliName) in \(pane.sessionLabel)")
            await reloadDashboardAsync()
        } catch {
            setError(formatError(error))
        }
    }

    public func importExisting() async {
        guard let core else { return }
        setError(nil)
        do {
            let report = try await Task.detached(priority: .userInitiated) {
                try core.importExistingSwitchers()
            }.value
            setImportReport(report)
            setBanner(
                "Imported \(report.claudeCliImported) Claude CLI, "
                    + "\(report.claudeDesktopImported) Desktop, \(report.codexImported) Codex, "
                    + "\(report.antigravityImported) Antigravity, \(report.grokBuildImported) Grok Build"
            )
            await reloadDashboardAsync()
            await refreshUsage(force: true)
        } catch {
            setError(formatError(error))
        }
    }

    public func redeemReset(provider: Provider, accountId: String, creditId: String?) async {
        guard let core else { return }
        setError(nil)
        do {
            let outcome = try await Task.detached(priority: .userInitiated) {
                try core.redeemRateLimitReset(
                    provider: provider,
                    accountQuery: accountId,
                    creditId: creditId
                )
            }.value
            setBanner(
                "\(Presentation.providerName(provider)) (\(outcome.accountLabel)): \(outcome.message)"
            )
            await reloadDashboardAsync()
            await refreshUsage(provider: provider, force: true)
        } catch {
            setError(formatError(error))
        }
    }

    /// One-click zero-revocation add flow: always saves back the active account, quits the GUI app,
    /// clears only local live credentials, and runs sign-in + auto-capture in the default terminal.
    public func addAccount(provider: Provider, forceQuit: Bool = false) async {
        guard let core, !isSwitching else { return }
        setSwitching(true)
        setError(nil)
        if forceQuit {
            setPendingForceQuit(nil)
        }
        defer { setSwitching(false) }

        do {
            let prep = try await Task.detached(priority: .userInitiated) {
                try core.prepareAddAccount(provider: provider, forceQuitApps: forceQuit)
            }.value
            setPendingForceQuit(nil)
            await reloadDashboardAsync()

            let launcher = terminal
            let title = "Add \(Presentation.providerName(provider))"
            let command = prep.finalizeCommand
            try await Task.detached(priority: .userInitiated) {
                try launcher.runCommand(command, title: title)
            }.value

            if let parked = prep.parkedAccountLabel {
                setBanner(
                    "Parked '\(parked)' safely. Finish \(Presentation.providerName(provider)) sign-in in your terminal."
                )
            } else {
                setBanner(
                    "Opened terminal to add \(Presentation.providerName(provider)) account; it will auto-capture."
                )
            }
        } catch let err as CoreError {
            if case .AppQuitTimedOut(let appName, let bundleId) = err {
                setPendingForceQuit(
                    PendingForceQuit(
                        provider: provider,
                        action: .addAccount,
                        appName: appName,
                        bundleId: bundleId
                    )
                )
            } else {
                setError(formatError(err))
            }
        } catch {
            setError(formatError(error))
        }
    }

    public func openCliLogin(provider: Provider) {
        guard let core else { return }
        let cmd = core.cliLoginCommand(provider: provider)
        let launcher = terminal
        let title = "\(Presentation.providerName(provider)) Login"
        Task {
            do {
                try await Task.detached(priority: .userInitiated) {
                    try launcher.runCommand(cmd, title: title)
                }.value
                setBanner("Opened terminal for `\(cmd)`.")
            } catch {
                setError("Could not open terminal: \(error.localizedDescription)")
            }
        }
    }

    public func togglePinnedProvider(_ provider: Provider) {
        var pinned = snapshot.settings.pinnedProviders
        if let idx = pinned.firstIndex(of: provider) {
            pinned.remove(at: idx)
        } else {
            pinned.append(provider)
        }
        applySettings(
            AppSettings(
                pollIntervalMinutes: snapshot.settings.pollIntervalMinutes,
                pinnedProviders: pinned,
                launchAtLogin: snapshot.settings.launchAtLogin,
                restartIdleRexPanes: snapshot.settings.restartIdleRexPanes,
                cautionThresholdPercent: snapshot.settings.cautionThresholdPercent,
                lowThresholdPercent: snapshot.settings.lowThresholdPercent
            )
        )
    }

    public func setPollInterval(_ minutes: UInt32) {
        applySettings(
            AppSettings(
                pollIntervalMinutes: minutes,
                pinnedProviders: snapshot.settings.pinnedProviders,
                launchAtLogin: snapshot.settings.launchAtLogin,
                restartIdleRexPanes: snapshot.settings.restartIdleRexPanes,
                cautionThresholdPercent: snapshot.settings.cautionThresholdPercent,
                lowThresholdPercent: snapshot.settings.lowThresholdPercent
            )
        )
        startPollingLoop()
    }

    public func setLaunchAtLogin(_ enabled: Bool) {
        guard !isDevBuild else { return }
        do {
            try loginItem.setEnabled(enabled)
            applySettings(
                AppSettings(
                    pollIntervalMinutes: snapshot.settings.pollIntervalMinutes,
                    pinnedProviders: snapshot.settings.pinnedProviders,
                    launchAtLogin: enabled,
                    restartIdleRexPanes: snapshot.settings.restartIdleRexPanes,
                    cautionThresholdPercent: snapshot.settings.cautionThresholdPercent,
                    lowThresholdPercent: snapshot.settings.lowThresholdPercent
                )
            )
        } catch {
            setError("Launch at Login failed: \(error.localizedDescription)")
        }
    }

    public func setRestartIdleRexPanes(_ enabled: Bool) {
        applySettings(
            AppSettings(
                pollIntervalMinutes: snapshot.settings.pollIntervalMinutes,
                pinnedProviders: snapshot.settings.pinnedProviders,
                launchAtLogin: snapshot.settings.launchAtLogin,
                restartIdleRexPanes: enabled,
                cautionThresholdPercent: snapshot.settings.cautionThresholdPercent,
                lowThresholdPercent: snapshot.settings.lowThresholdPercent
            )
        )
    }

    public func setUsageThresholds(caution: UInt8, low: UInt8) {
        let clampedCaution = max(UInt8(2), min(UInt8(95), caution))
        let clampedLow = max(UInt8(1), min(clampedCaution - 1, low))
        applySettings(
            AppSettings(
                pollIntervalMinutes: snapshot.settings.pollIntervalMinutes,
                pinnedProviders: snapshot.settings.pinnedProviders,
                launchAtLogin: snapshot.settings.launchAtLogin,
                restartIdleRexPanes: snapshot.settings.restartIdleRexPanes,
                cautionThresholdPercent: clampedCaution,
                lowThresholdPercent: clampedLow
            )
        )
    }

    func applySettings(_ settings: AppSettings) {
        guard let core else { return }
        settingsGeneration &+= 1
        let generation = settingsGeneration
        setSnapshot(Self.recomputingLevels(for: snapshot, settings: settings))
        settingsSaveTask?.cancel()
        settingsSaveTask = Task {
            do {
                let saved = try await Task.detached(priority: .userInitiated) {
                    try core.updateSettings(settings: settings)
                }.value
                guard !Task.isCancelled, self.settingsGeneration == generation else { return }
                setSnapshot(Self.recomputingLevels(for: snapshot, settings: saved))
            } catch {
                guard !Task.isCancelled, self.settingsGeneration == generation else { return }
                setError(formatError(error))
            }
        }
    }

    private static func recomputingLevels(
        for snapshot: DashboardSnapshot,
        settings: AppSettings,
        now: Date = Date()
    ) -> DashboardSnapshot {
        let caution = settings.cautionThresholdPercent
        let low = settings.lowThresholdPercent
        var overallWorst: UsageLevel = .unknown

        let providers = snapshot.providers.map { card in
            let accounts = card.accounts.map { acct in
                let tightest =
                    acct.usage.windows
                    .map { Presentation.effectiveRemainingPercent(for: $0, now: now) }
                    .min() ?? acct.tightestRemainingPercent
                let level: UsageLevel =
                    tightest.map {
                        Presentation.windowLevel(
                            remainingPercent: $0,
                            cautionThreshold: caution,
                            lowThreshold: low
                        )
                    } ?? .unknown
                return AccountView(
                    id: acct.id,
                    provider: acct.provider,
                    label: acct.label,
                    email: acct.email,
                    planName: acct.planName,
                    manualResetAtIso: acct.manualResetAtIso,
                    isActive: acct.isActive,
                    capturedAtIso: acct.capturedAtIso,
                    lastUsedAtIso: acct.lastUsedAtIso,
                    usage: acct.usage,
                    usageLevel: level,
                    tightestRemainingPercent: tightest,
                    nextResetAtIso: acct.nextResetAtIso
                )
            }
            let cardLevel = accounts.first(where: \.isActive)?.usageLevel ?? .unknown
            if severity(of: cardLevel) >= severity(of: overallWorst) {
                overallWorst = cardLevel
            }
            return ProviderCard(
                provider: card.provider,
                activeAccountId: card.activeAccountId,
                accounts: accounts,
                worstLevel: cardLevel,
                cliAvailable: card.cliAvailable,
                guiAppRunning: card.guiAppRunning
            )
        }

        return DashboardSnapshot(
            providers: providers,
            worstLevel: overallWorst,
            settings: settings,
            busyRexPanes: snapshot.busyRexPanes
        )
    }

    private static func severity(of level: UsageLevel) -> UInt8 {
        switch level {
        case .out: 4
        case .low: 3
        case .caution: 2
        case .healthy: 1
        case .unknown: 0
        }
    }

    func installSleepWakeObservers() {
        let center = NSWorkspace.shared.notificationCenter
        sleepObserver = center.addObserver(
            forName: NSWorkspace.willSleepNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.isSleeping = true
            }
        }
        wakeObserver = center.addObserver(
            forName: NSWorkspace.didWakeNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.isSleeping = false
                await self?.refreshUsage(force: false)
            }
        }
    }

    func startPollingLoop() {
        pollTask?.cancel()
        pollTask = Task { [weak self] in
            while !Task.isCancelled {
                let minutes = max(1, Int(self?.snapshot.settings.pollIntervalMinutes ?? 5))
                try? await Task.sleep(for: .seconds(minutes * 60))
                guard !Task.isCancelled else { break }
                if self?.isSleeping == false {
                    await self?.refreshUsage(force: false)
                }
            }
        }
    }

    func formatError(_ error: Error) -> String {
        if let coreErr = error as? CoreError {
            switch coreErr {
            case .AppQuitTimedOut(let appName, _):
                return "\(appName) did not quit cleanly within 5s."
            case .AccountNotFound(let provider, let query):
                return "Account '\(query)' not found for \(provider)."
            case .AccountAlreadyExists(let provider, let label):
                return "Account '\(label)' already exists for \(provider)."
            case .NoActiveSession(let provider, let detail):
                return "No active \(provider) session: \(detail)"
            case .Keychain(let message),
                .Io(let message),
                .Serialization(let message),
                .Process(let message),
                .Rex(let message),
                .Usage(let message),
                .Import(let message):
                return message
            }
        }
        return error.localizedDescription
    }
}
