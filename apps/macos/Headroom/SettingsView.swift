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

            Section("Accounts & Reserves") {
                let enrolledCards = model.snapshot.providers.filter { !$0.accounts.isEmpty }
                if enrolledCards.isEmpty {
                    Text("No accounts enrolled. Click + in the menu bar to add one.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(enrolledCards, id: \.provider) { card in
                        ForEach(card.accounts, id: \.id) { acct in
                            AccountReserveRow(account: acct, model: model)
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

private struct AccountReserveRow: View {
    let account: AccountView
    let model: AppModel
    @State private var floor: UInt8

    private static let floorOptions: [UInt8] = Array(stride(from: UInt8(0), through: 95, by: 5))

    init(account: AccountView, model: AppModel) {
        self.account = account
        self.model = model
        self._floor = State(initialValue: account.reserveFloorPercent)
    }

    var body: some View {
        HStack(spacing: 8) {
            ProviderIconView(provider: account.provider, size: 14)

            Text(account.label)
                .lineLimit(1)
                .truncationMode(.middle)

            Spacer(minLength: 8)

            Picker("Reserve", selection: $floor) {
                ForEach(Self.floorOptions, id: \.self) { value in
                    Text(value == 0 ? "No min" : "\(value)% min").tag(value)
                }
            }
            .labelsHidden()
            .controlSize(.small)
            .fixedSize()
            .onChange(of: floor) { _, newValue in
                if newValue != account.reserveFloorPercent {
                    model.setReserveFloor(
                        provider: account.provider,
                        accountId: account.id,
                        floorPercent: newValue
                    )
                }
            }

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
        .onChange(of: account.reserveFloorPercent) { _, newValue in
            floor = newValue
        }
    }
}
