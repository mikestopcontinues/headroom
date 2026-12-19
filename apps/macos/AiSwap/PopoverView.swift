import AiSwapCore
import AiSwapKit
import AppModels
import SwiftUI

struct PopoverView: View {
    let model: AppModel
    @Environment(\.openWindow) private var openWindow
    @State private var capturingProvider: Provider?
    @State private var captureLabel = ""
    @State private var captureFloor = 20

    var body: some View {
        VStack(spacing: 0) {
            headerBar
            Divider()

            ScrollView {
                VStack(alignment: .leading, spacing: 10) {
                    if let pending = model.pendingForceQuit {
                        forceQuitCard(pending)
                    }

                    if !model.snapshot.busyRexPanes.isEmpty {
                        busyRexCard(model.snapshot.busyRexPanes)
                    }

                    if !model.hasAnyEnrolledAccounts {
                        emptyImportCard
                    }

                    if let capturingProvider {
                        captureInlineForm(provider: capturingProvider)
                    }

                    ForEach(model.snapshot.providers, id: \.provider) { card in
                        ProviderCardView(
                            card: card,
                            isBusy: model.isSwitching,
                            onSwitch: { acct in
                                Task {
                                    await model.switchAccount(
                                        provider: card.provider,
                                        accountId: acct.id,
                                        accountLabel: acct.label
                                    )
                                }
                            },
                            onRedeemReset: { acct, creditId in
                                Task {
                                    await model.redeemReset(
                                        provider: card.provider,
                                        accountId: acct.id,
                                        creditId: creditId
                                    )
                                }
                            },
                            onBeginCapture: {
                                captureLabel = ""
                                captureFloor = card.accounts.isEmpty ? 20 : 0
                                capturingProvider = card.provider
                            },
                            onCliLogin: {
                                model.openCliLogin(provider: card.provider)
                            }
                        )
                    }
                }
                .padding(12)
            }
            .frame(minHeight: 420, idealHeight: 540, maxHeight: 620)

            Divider()
            footerBar
        }
        .frame(width: 416)
        .onAppear {
            model.reloadDashboard()
        }
    }

    private var headerBar: some View {
        HStack(spacing: 8) {
            Text("AI Swap")
                .font(.headline)

            Spacer()

            Button {
                Task { await model.refreshUsage(force: true) }
            } label: {
                if model.isRefreshing {
                    ProgressView()
                        .controlSize(.small)
                } else {
                    Image(systemName: "arrow.clockwise")
                }
            }
            .buttonStyle(.borderless)
            .help("Refresh usage now")
            .disabled(model.isRefreshing)

            Button {
                openWindow(id: Navigation.settingsID)
                NSApp.activate(ignoringOtherApps: true)
            } label: {
                Image(systemName: "gearshape")
            }
            .buttonStyle(.borderless)
            .help("Settings")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
    }

    private func forceQuitCard(_ pending: PendingForceQuit) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(
                "\(pending.appName) did not quit cleanly",
                systemImage: "exclamationmark.triangle.fill"
            )
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(.orange)

            Text(
                "Switch to '\(pending.accountLabel)' was aborted safely to protect app data. "
                    + "Close open dialogs or force quit to retry."
            )
            .font(.caption)
            .foregroundStyle(.secondary)

            HStack {
                Button("Cancel") {
                    model.dismissForceQuit()
                }
                .controlSize(.small)

                Spacer()

                Button("Force Quit & Retry", role: .destructive) {
                    Task { await model.confirmForceQuitSwitch() }
                }
                .buttonStyle(.borderedProminent)
                .tint(.red)
                .controlSize(.small)
            }
        }
        .padding(10)
        .background(.orange.opacity(0.1), in: RoundedRectangle(cornerRadius: 8))
    }

    private func busyRexCard(_ panes: [RexPaneInfo]) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Label("Busy Rex CLI Panes (\(panes.count))", systemImage: "terminal")
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)

            ForEach(panes, id: \.blockId) { pane in
                HStack(spacing: 8) {
                    VStack(alignment: .leading, spacing: 1) {
                        Text("\(pane.cliName) · \(pane.sessionLabel)")
                            .font(.caption.weight(.medium))
                        Text(pane.cwd ?? pane.blockLabel)
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    Spacer()
                    Button("Restart") {
                        Task { await model.restartRexPane(pane) }
                    }
                    .controlSize(.mini)
                }
            }
        }
        .padding(10)
        .background(.quaternary.opacity(0.45), in: RoundedRectangle(cornerRadius: 8))
    }

    private var emptyImportCard: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                Text("Migrate existing switchers")
                    .font(.subheadline.weight(.medium))
                Text("Import saved accounts from cswap, cdswap, and codex-auth.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Spacer()
            Button("Import") {
                Task { await model.importExisting() }
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.small)
        }
        .padding(10)
        .background(.quaternary.opacity(0.45), in: RoundedRectangle(cornerRadius: 8))
    }

    private func captureInlineForm(provider: Provider) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Save current \(Presentation.providerName(provider)) login")
                .font(.subheadline.weight(.semibold))

            TextField("Slot name (e.g. Personal, Work)", text: $captureLabel)
                .textFieldStyle(.roundedBorder)

            HStack {
                Text("Min reserve floor: \(captureFloor)%")
                    .font(.caption)
                    .monospacedDigit()
                Spacer()
                Stepper("", value: $captureFloor, in: 0...95, step: 5)
                    .labelsHidden()
                    .controlSize(.small)
            }

            HStack {
                Button("Cancel") {
                    capturingProvider = nil
                }
                .controlSize(.small)
                Spacer()
                Button("Save Account") {
                    let chosenLabel = captureLabel
                    let chosenFloor = UInt8(captureFloor)
                    capturingProvider = nil
                    Task {
                        await model.captureCurrent(
                            provider: provider,
                            label: chosenLabel,
                            floorPercent: chosenFloor
                        )
                    }
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
            }
        }
        .padding(10)
        .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 8))
    }

    private var footerBar: some View {
        HStack(spacing: 8) {
            if let error = model.lastErrorMessage {
                Text(error)
                    .font(.caption)
                    .foregroundStyle(.red)
                    .lineLimit(2)
            } else if let banner = model.lastBannerMessage {
                Text(banner)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            } else {
                Text("Personal reserves protected")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            Spacer()

            Button("Quit") {
                NSApplication.shared.terminate(nil)
            }
            .buttonStyle(.borderless)
            .font(.caption)
            .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
    }
}

private struct ProviderCardView: View {
    let card: ProviderCard
    let isBusy: Bool
    let onSwitch: (AccountView) -> Void
    let onRedeemReset: (AccountView, String?) -> Void
    let onBeginCapture: () -> Void
    let onCliLogin: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 7) {
                ProviderIconView(provider: card.provider, size: 17)

                Text(Presentation.providerName(card.provider))
                    .font(.subheadline.weight(.semibold))

                if card.guiAppRunning {
                    Text("\(Presentation.providerGuiAppName(card.provider)) open")
                        .font(.caption2)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(.secondary.opacity(0.14), in: Capsule())
                        .foregroundStyle(.secondary)
                }

                Spacer()

                Menu {
                    Button("Capture Current Account…", action: onBeginCapture)
                    Button("Sign In via CLI…", action: onCliLogin)
                } label: {
                    Image(systemName: "plus.circle")
                        .font(.system(size: 13))
                        .foregroundStyle(.secondary)
                }
                .menuStyle(.borderlessButton)
                .frame(width: 22)
            }

            if card.accounts.isEmpty {
                HStack {
                    Text("No accounts enrolled")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Spacer()
                    Button("Capture Current", action: onBeginCapture)
                        .controlSize(.mini)
                }
            } else {
                VStack(spacing: 6) {
                    ForEach(card.accounts, id: \.id) { acct in
                        AccountRowView(
                            account: acct,
                            isBusy: isBusy,
                            onSelect: { onSwitch(acct) },
                            onRedeemReset: { creditId in onRedeemReset(acct, creditId) }
                        )
                    }
                }
            }
        }
        .padding(10)
        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 10))
    }
}

private struct AccountRowView: View {
    let account: AccountView
    let isBusy: Bool
    let onSelect: () -> Void
    let onRedeemReset: (String?) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            Button {
                if !account.isActive {
                    onSelect()
                }
            } label: {
                VStack(alignment: .leading, spacing: 5) {
                    HStack(spacing: 6) {
                        Image(
                            systemName: account.isActive
                                ? "checkmark.circle.fill" : "circle"
                        )
                        .font(.system(size: 12))
                        .foregroundStyle(account.isActive ? Color.accentColor : Color.secondary)

                        Text(account.label)
                            .font(.callout.weight(account.isActive ? .semibold : .regular))
                            .lineLimit(1)

                        if let plan = account.planName, !plan.isEmpty {
                            Text(plan)
                                .font(.caption2)
                                .padding(.horizontal, 5)
                                .padding(.vertical, 1)
                                .background(.secondary.opacity(0.14), in: Capsule())
                                .foregroundStyle(.secondary)
                        }

                        Spacer()

                        Text(Presentation.formatRemainingPercent(account.tightestRemainingPercent))
                            .font(.callout.weight(.semibold).monospacedDigit())
                            .foregroundStyle(healthColor(account.reserveHealth))
                    }

                    CapacityBar(
                        remainingPercent: account.tightestRemainingPercent,
                        reserveFloorPercent: account.reserveFloorPercent,
                        health: account.reserveHealth
                    )
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(isBusy)

            HStack(spacing: 6) {
                if let reset = Presentation.formatResetSummary(iso: account.nextResetAtIso) {
                    Text(reset)
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                } else if let err = account.usage.errorMessage {
                    Text(err)
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }

                Spacer()

                if account.reserveFloorPercent > 0 {
                    Text("Min \(account.reserveFloorPercent)%")
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(.secondary)
                }

                if !account.isActive {
                    Button("Switch") {
                        onSelect()
                    }
                    .controlSize(.mini)
                    .disabled(isBusy)
                }

                if account.usage.availableResetsCount > 0 {
                    Menu {
                        if account.usage.resetCredits.isEmpty {
                            Button("Redeem next available reset") {
                                onRedeemReset(nil)
                            }
                        } else {
                            ForEach(account.usage.resetCredits, id: \.id) { credit in
                                Button {
                                    onRedeemReset(credit.id)
                                } label: {
                                    Text(creditMenuLabel(credit))
                                }
                                .disabled(!credit.usableNow)
                            }
                        }
                    } label: {
                        Text("Reset (\(account.usage.availableResetsCount))")
                            .font(.caption2.weight(.medium).monospacedDigit())
                    }
                    .menuStyle(.borderedButton)
                    .controlSize(.mini)
                    .fixedSize()
                }
            }

            if !account.usage.windows.isEmpty {
                VStack(alignment: .leading, spacing: 3) {
                    ForEach(account.usage.windows, id: \.id) { window in
                        HStack(spacing: 6) {
                            Text(window.label)
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                            Spacer()
                            Text("\(Int(window.remainingPercent.rounded()))% left")
                                .font(.caption2.weight(.medium).monospacedDigit())
                                .foregroundStyle(.secondary)
                            if let windowReset = Presentation.formatResetSummary(
                                iso: window.resetsAtIso
                            ) {
                                Text("· \(windowReset)")
                                    .font(.caption2)
                                    .foregroundStyle(.tertiary)
                            }
                        }
                    }
                }
                .padding(.top, 2)
            }
        }
        .padding(8)
        .background(
            account.isActive
                ? Color.accentColor.opacity(0.08) : Color.primary.opacity(0.03),
            in: RoundedRectangle(cornerRadius: 7)
        )
    }

    private func creditMenuLabel(_ credit: ResetCredit) -> String {
        var parts = [credit.title]
        if credit.resetsLeft > 1 {
            parts.append("(\(credit.resetsLeft) left)")
        }
        if let exp = Presentation.formatResetSummary(iso: credit.expiresAtIso) {
            let expClean = exp.replacingOccurrences(of: "Resets ", with: "Expires ")
            parts.append("· \(expClean)")
        }
        if !credit.usableNow, let desc = credit.description, !desc.isEmpty {
            parts.append("· \(desc)")
        }
        return parts.joined(separator: " ")
    }

    private func healthColor(_ health: ReserveHealth) -> Color {
        switch health {
        case .healthy:
            return .primary
        case .approaching:
            return .orange
        case .breached:
            return .red
        case .unknown:
            return .secondary
        }
    }
}

private struct CapacityBar: View {
    let remainingPercent: Double?
    let reserveFloorPercent: UInt8
    let health: ReserveHealth

    var body: some View {
        GeometryReader { geo in
            let width = geo.size.width
            let fillFraction = max(0, min(1, (remainingPercent ?? 0) / 100.0))
            let floorFraction = max(0, min(1, Double(reserveFloorPercent) / 100.0))

            ZStack(alignment: .leading) {
                Capsule()
                    .fill(.secondary.opacity(0.18))
                    .frame(height: 5)

                if remainingPercent != nil {
                    Capsule()
                        .fill(barColor)
                        .frame(width: width * fillFraction, height: 5)
                }

                if reserveFloorPercent > 0 {
                    Rectangle()
                        .fill(.primary.opacity(0.55))
                        .frame(width: 1.5, height: 9)
                        .offset(x: max(0, width * floorFraction - 0.75))
                }
            }
            .frame(maxHeight: .infinity, alignment: .center)
        }
        .frame(height: 10)
    }

    private var barColor: Color {
        switch health {
        case .healthy:
            return .green
        case .approaching:
            return .orange
        case .breached:
            return .red
        case .unknown:
            return .secondary
        }
    }
}
