import AppModels
import HeadroomCore
import HeadroomKit
import SwiftUI

struct SettingsView: View {
    let model: AppModel
    let updater: UpdaterController

    private static let meterColumns = [
        GridItem(.flexible(), alignment: .leading),
        GridItem(.flexible(), alignment: .leading),
    ]

    private static let cautionOptions: [UInt8] = Array(stride(from: UInt8(10), through: 90, by: 5))
    private static let lowOptions: [UInt8] = Array(stride(from: UInt8(5), through: 85, by: 5))

    var body: some View {
        Form {
            Section("General") {
                if model.isDevBuild {
                    Toggle(isOn: .constant(false)) {
                        VStack(alignment: .leading, spacing: 1) {
                            Text("Launch at login")
                            Text("Disabled in Headroom Dev · inherits prod settings on launch")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                    .disabled(true)
                } else {
                    Toggle(
                        "Launch at login",
                        isOn: Binding(
                            get: { model.snapshot.settings.launchAtLogin },
                            set: { model.setLaunchAtLogin($0) }
                        )
                    )
                }

                Toggle(
                    "Restart idle Rex CLI panes on switch",
                    isOn: Binding(
                        get: { model.snapshot.settings.restartIdleRexPanes },
                        set: { model.setRestartIdleRexPanes($0) }
                    )
                )

                LabeledContent {
                    Picker(
                        "Background refresh",
                        selection: Binding(
                            get: { model.snapshot.settings.pollIntervalMinutes },
                            set: { model.setPollInterval($0) }
                        )
                    ) {
                        Text("Every 5 min").tag(UInt32(5))
                        Text("Every 7 min").tag(UInt32(7))
                        Text("Every 10 min").tag(UInt32(10))
                        Text("Every 15 min").tag(UInt32(15))
                    }
                    .labelsHidden()
                    .fixedSize()
                } label: {
                    VStack(alignment: .leading, spacing: 1) {
                        Text("Background refresh")
                        Text("Refreshes every 60s while menu is open")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }

                if updater.isConfigured {
                    Toggle(
                        "Automatically check for updates",
                        isOn: Binding(
                            get: { updater.automaticallyChecksForUpdates },
                            set: { updater.automaticallyChecksForUpdates = $0 }
                        )
                    )

                    LabeledContent("Updates") {
                        HStack(spacing: 8) {
                            Text(updater.versionDisplayString)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                            Button("Check Now…") {
                                updater.checkForUpdates()
                            }
                            .controlSize(.small)
                            .disabled(!updater.canCheckForUpdates)
                        }
                    }
                } else {
                    LabeledContent("Version") {
                        Text(updater.versionDisplayString)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
            }

            Section("Menu Bar Meters") {
                LazyVGrid(columns: Self.meterColumns, alignment: .leading, spacing: 8) {
                    ForEach(model.snapshot.providers, id: \.provider) { card in
                        let pinned = model.snapshot.settings.pinnedProviders.contains(card.provider)
                        Toggle(
                            isOn: Binding(
                                get: { pinned },
                                set: { _ in model.togglePinnedProvider(card.provider) }
                            )
                        ) {
                            HStack(spacing: 6) {
                                ProviderIconView(provider: card.provider, size: 14)
                                Text(Presentation.providerName(card.provider))
                            }
                        }
                        .toggleStyle(.checkbox)
                    }
                }
                .padding(.vertical, 2)
            }

            Section {
                LabeledContent {
                    Picker(
                        "Caution",
                        selection: Binding(
                            get: { model.snapshot.settings.cautionThresholdPercent },
                            set: { newCaution in
                                let currentLow = model.snapshot.settings.lowThresholdPercent
                                let adjustedLow =
                                    currentLow >= newCaution
                                    ? max(UInt8(5), newCaution - 5)
                                    : currentLow
                                model.setUsageThresholds(caution: newCaution, low: adjustedLow)
                            }
                        )
                    ) {
                        ForEach(Self.cautionOptions, id: \.self) { value in
                            Text("≤ \(value)% left").tag(value)
                        }
                    }
                    .labelsHidden()
                    .fixedSize()
                } label: {
                    HStack(spacing: 6) {
                        Circle()
                            .fill(.yellow)
                            .frame(width: 8, height: 8)
                        Text("Caution")
                    }
                }

                LabeledContent {
                    Picker(
                        "Low",
                        selection: Binding(
                            get: { model.snapshot.settings.lowThresholdPercent },
                            set: { newLow in
                                let currentCaution = model.snapshot.settings.cautionThresholdPercent
                                let adjustedCaution =
                                    newLow >= currentCaution
                                    ? min(UInt8(90), newLow + 5)
                                    : currentCaution
                                model.setUsageThresholds(caution: adjustedCaution, low: newLow)
                            }
                        )
                    ) {
                        ForEach(Self.lowOptions, id: \.self) { value in
                            Text("≤ \(value)% left").tag(value)
                        }
                    }
                    .labelsHidden()
                    .fixedSize()
                } label: {
                    HStack(spacing: 6) {
                        Circle()
                            .fill(.orange)
                            .frame(width: 8, height: 8)
                        Text("Low")
                    }
                }

                LabeledContent {
                    Text("0% left")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                } label: {
                    HStack(spacing: 6) {
                        Circle()
                            .fill(.red)
                            .frame(width: 8, height: 8)
                        Text("Out")
                    }
                }
            } header: {
                Text("Usage Thresholds")
            }

            Section("Accounts") {
                let enrolledCards = model.snapshot.providers.filter { !$0.accounts.isEmpty }
                if enrolledCards.isEmpty {
                    Text("No accounts enrolled. Click + in the menu bar to add one.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(enrolledCards, id: \.provider) { card in
                        ForEach(card.accounts, id: \.id) { acct in
                            AccountSettingsRow(account: acct, model: model)
                        }
                    }
                }
            }
        }
        .formStyle(.grouped)
        .scrollDisabled(true)
        .contentMargins(.horizontal, 10, for: .scrollContent)
        .contentMargins(.vertical, 6, for: .scrollContent)
        .frame(width: 420)
        .fixedSize(horizontal: false, vertical: true)
        .onAppear {
            model.reloadDashboard()
        }
    }
}

private struct AccountSettingsRow: View {
    let account: AccountView
    let model: AppModel

    var body: some View {
        HStack(spacing: 8) {
            ProviderIconView(provider: account.provider, size: 14)

            Text(account.label)
                .lineLimit(1)
                .truncationMode(.middle)

            Spacer(minLength: 8)

            Button(role: .destructive) {
                model.deleteAccount(provider: account.provider, accountId: account.id)
            } label: {
                Image(systemName: "trash")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            .buttonStyle(.borderless)
            .disabled(model.isDevBuild)
            .help(
                model.isDevBuild
                    ? "Disabled in Headroom Dev to protect production Keychain slots"
                    : "Remove account from vault"
            )
        }
    }
}
