import AiSwapCore
import AiSwapKit
import AppModels
import SwiftUI

struct SettingsView: View {
    let model: AppModel

    var body: some View {
        TabView {
            generalTab
                .tabItem { Label("General", systemImage: "gearshape") }

            accountsTab
                .tabItem { Label("Accounts & Reserves", systemImage: "shield.lefthalf.filled") }

            importTab
                .tabItem { Label("Import", systemImage: "square.and.arrow.down") }
        }
        .padding(16)
        .frame(minWidth: 500, minHeight: 380)
    }

    private var generalTab: some View {
        Form {
            Section("System") {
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
                    "Usage refresh interval",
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

            Section("Pinned Menu Bar Meters") {
                ForEach(model.snapshot.providers, id: \.provider) { card in
                    let pinned = model.snapshot.settings.pinnedProviders.contains(card.provider)
                    Toggle(
                        isOn: Binding(
                            get: { pinned },
                            set: { _ in model.togglePinnedProvider(card.provider) }
                        )
                    ) {
                        HStack(spacing: 7) {
                            ProviderIconView(provider: card.provider, size: 16)
                            Text(Presentation.providerName(card.provider))
                        }
                    }
                }
            }
        }
        .formStyle(.grouped)
    }

    private var accountsTab: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                ForEach(model.snapshot.providers, id: \.provider) { card in
                    VStack(alignment: .leading, spacing: 8) {
                        HStack(spacing: 7) {
                            ProviderIconView(provider: card.provider, size: 18)
                            Text(Presentation.providerName(card.provider))
                                .font(.headline)
                        }

                        if card.accounts.isEmpty {
                            Text("No enrolled accounts.")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        } else {
                            ForEach(card.accounts, id: \.id) { acct in
                                AccountSettingsRow(account: acct, model: model)
                            }
                        }
                    }
                    .padding(12)
                    .background(.background.secondary, in: RoundedRectangle(cornerRadius: 10))
                }
            }
            .padding(4)
        }
    }

    private var importTab: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Import from existing switchers")
                .font(.headline)

            Text(
                "Imports saved accounts non-destructively from ~/.claude-swap-backup (cswap), "
                    + "~/.local/state/cdswap/logins (cdswap), and ~/.codex/accounts (codex-auth), "
                    + "and captures your active Antigravity and Grok Build logins if not yet enrolled."
            )
            .font(.callout)
            .foregroundStyle(.secondary)

            Button("Run Importer Now") {
                Task { await model.importExisting() }
            }
            .buttonStyle(.borderedProminent)

            if let report = model.lastImportReport {
                GroupBox("Last Import Result") {
                    VStack(alignment: .leading, spacing: 6) {
                        Text("Claude CLI imported: \(report.claudeCliImported)")
                        Text("Claude Desktop imported: \(report.claudeDesktopImported)")
                        Text("Codex imported: \(report.codexImported)")
                        Text("Antigravity imported: \(report.antigravityImported)")
                        Text("Grok Build imported: \(report.grokBuildImported)")
                        Text("Skipped existing: \(report.skippedExisting)")
                        ForEach(report.warnings, id: \.self) { warning in
                            Text("• \(warning)")
                                .font(.caption)
                                .foregroundStyle(.orange)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(4)
                }
            }

            Spacer()
        }
        .padding(8)
    }
}

private struct AccountSettingsRow: View {
    let account: AccountView
    let model: AppModel
    @State private var floor: Int
    @State private var manualResetText: String

    init(account: AccountView, model: AppModel) {
        self.account = account
        self.model = model
        self._floor = State(initialValue: Int(account.reserveFloorPercent))
        self._manualResetText = State(initialValue: account.manualResetAtIso ?? "")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(account.label)
                    .font(.subheadline.weight(.medium))
                if account.isActive {
                    Text("Active")
                        .font(.caption2)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(Color.accentColor.opacity(0.16), in: Capsule())
                }
                Spacer()
                Button(role: .destructive) {
                    model.deleteAccount(provider: account.provider, accountId: account.id)
                } label: {
                    Image(systemName: "trash")
                }
                .buttonStyle(.borderless)
                .help("Remove slot from vault")
            }

            HStack(spacing: 12) {
                Text("Reserve floor: \(floor)%")
                    .font(.caption.monospacedDigit())
                    .frame(width: 115, alignment: .leading)

                Slider(
                    value: Binding(
                        get: { Double(floor) },
                        set: { newVal in
                            let snapped = Int((newVal / 5.0).rounded()) * 5
                            floor = max(0, min(95, snapped))
                        }
                    ),
                    in: 0...95,
                    step: 5,
                    onEditingChanged: { editing in
                        if !editing {
                            model.setReserveFloor(
                                provider: account.provider,
                                accountId: account.id,
                                floorPercent: UInt8(floor)
                            )
                        }
                    }
                )
            }

            HStack(spacing: 8) {
                Text("Manual reset:")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                TextField("YYYY-MM-DD (optional)", text: $manualResetText)
                    .textFieldStyle(.roundedBorder)
                    .font(.caption)
                    .onSubmit {
                        model.setManualResetDate(
                            provider: account.provider,
                            accountId: account.id,
                            dateIso: manualResetText.isEmpty ? nil : manualResetText
                        )
                    }
            }
        }
        .onChange(of: account.reserveFloorPercent) { _, newValue in
            floor = Int(newValue)
        }
        .onChange(of: account.manualResetAtIso) { _, newValue in
            manualResetText = newValue ?? ""
        }
        .padding(8)
        .background(.background, in: RoundedRectangle(cornerRadius: 6))
    }
}
