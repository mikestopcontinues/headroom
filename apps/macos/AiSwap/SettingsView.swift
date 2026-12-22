import AiSwapCore
import AiSwapKit
import AppModels
import SwiftUI

struct SettingsView: View {
    let model: AppModel

    var body: some View {
        Form {
            Section("General") {
                Toggle(
                    "Launch AI Swap at Login",
                    isOn: Binding(
                        get: { model.snapshot.settings.launchAtLogin },
                        set: { model.setLaunchAtLogin($0) }
                    )
                )

                Toggle(
                    "Auto-restart idle Rex CLI panes on switch",
                    isOn: Binding(
                        get: { model.snapshot.settings.restartIdleRexPanes },
                        set: { model.setRestartIdleRexPanes($0) }
                    )
                )

                Picker(
                    "Background refresh",
                    selection: Binding(
                        get: { model.snapshot.settings.pollIntervalMinutes },
                        set: { model.setPollInterval($0) }
                    )
                ) {
                    Text("Every 5 minutes").tag(UInt32(5))
                    Text("Every 7 minutes").tag(UInt32(7))
                    Text("Every 10 minutes").tag(UInt32(10))
                    Text("Every 15 minutes").tag(UInt32(15))
                }
            }

            Section("Menu Bar Meters") {
                ForEach(model.snapshot.providers, id: \.provider) { card in
                    let pinned = model.snapshot.settings.pinnedProviders.contains(card.provider)
                    Toggle(
                        isOn: Binding(
                            get: { pinned },
                            set: { _ in model.togglePinnedProvider(card.provider) }
                        )
                    ) {
                        HStack(spacing: 7) {
                            ProviderIconView(provider: card.provider, size: 15)
                            Text(Presentation.providerName(card.provider))
                        }
                    }
                }
            }

            Section("Accounts & Reserves") {
                let enrolledCards = model.snapshot.providers.filter { !$0.accounts.isEmpty }
                if enrolledCards.isEmpty {
                    Text("No accounts enrolled yet. Click + in the menu bar to add one.")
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
        .frame(width: 460, height: 500)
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
            .frame(width: 96)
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
            }
            .buttonStyle(.borderless)
            .help("Remove account from vault")
        }
        .onChange(of: account.reserveFloorPercent) { _, newValue in
            floor = newValue
        }
    }
}
