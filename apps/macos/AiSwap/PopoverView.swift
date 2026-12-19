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

            VStack(alignment: .leading, spacing: 0) {
                if let pending = model.pendingForceQuit {
                    forceQuitBanner(pending)
                    Divider()
                }

                if !model.snapshot.busyRexPanes.isEmpty {
                    busyRexBanner(model.snapshot.busyRexPanes)
                    Divider()
                }

                if !model.hasAnyEnrolledAccounts {
                    emptyImportBanner
                    Divider()
                }

                if let capturingProvider {
                    captureInlineForm(provider: capturingProvider)
                    Divider()
                }

                ForEach(Array(model.snapshot.providers.enumerated()), id: \.element.provider) {
                    index,
                    card in
                    if index > 0 {
                        Rectangle()
                            .fill(.primary.opacity(0.24))
                            .frame(height: 1.5)
                    }

                    ProviderSectionView(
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
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                }
            }

            Divider()
            footerBar
        }
        .frame(width: 520)
        .fixedSize(horizontal: false, vertical: true)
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
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
    }

    private func forceQuitBanner(_ pending: PendingForceQuit) -> some View {
        HStack(alignment: .center, spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(.orange)

            VStack(alignment: .leading, spacing: 2) {
                Text("\(pending.appName) did not quit cleanly")
                    .font(.subheadline.weight(.semibold))
                Text(
                    "Switch to '\(pending.accountLabel)' aborted safely. Close open dialogs or force quit."
                )
                .font(.caption)
                .foregroundStyle(.secondary)
            }

            Spacer()

            Button("Cancel") {
                model.dismissForceQuit()
            }
            .controlSize(.small)

            Button("Force Quit & Retry", role: .destructive) {
                Task { await model.confirmForceQuitSwitch() }
            }
            .buttonStyle(.borderedProminent)
            .tint(.red)
            .controlSize(.small)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
    }

    private func busyRexBanner(_ panes: [RexPaneInfo]) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Busy Rex CLI Panes (\(panes.count))")
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)

            ForEach(panes, id: \.blockId) { pane in
                HStack(spacing: 8) {
                    Text("\(pane.cliName) · \(pane.sessionLabel)")
                        .font(.caption.weight(.medium))
                    Text(pane.cwd ?? pane.blockLabel)
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                    Spacer()
                    Button("Restart") {
                        Task { await model.restartRexPane(pane) }
                    }
                    .controlSize(.mini)
                }
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
    }

    private var emptyImportBanner: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                Text("Import existing accounts")
                    .font(.subheadline.weight(.medium))
                Text("Pull saved Claude, Codex, Antigravity, and Grok Build logins.")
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
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
    }

    private func captureInlineForm(provider: Provider) -> some View {
        HStack(spacing: 10) {
            Text(Presentation.providerName(provider))
                .font(.subheadline.weight(.semibold))

            TextField("Slot name (e.g. Personal, Work)", text: $captureLabel)
                .textFieldStyle(.roundedBorder)

            Stepper("Min \(captureFloor)%", value: $captureFloor, in: 0...95, step: 5)
                .font(.caption.monospacedDigit())
                .controlSize(.small)
                .fixedSize()

            Button("Cancel") {
                capturingProvider = nil
            }
            .controlSize(.small)

            Button("Save") {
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
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
    }

    private var footerBar: some View {
        HStack(spacing: 8) {
            if let error = model.lastErrorMessage {
                Text(error)
                    .font(.caption)
                    .foregroundStyle(.red)
                    .lineLimit(1)
            } else if let banner = model.lastBannerMessage {
                Text(banner)
                    .font(.caption)
                    .foregroundStyle(.primary.opacity(0.8))
                    .lineLimit(1)
            } else {
                Text("Personal reserves protected")
                    .font(.caption)
                    .foregroundStyle(.primary.opacity(0.72))
            }

            Spacer()

            Button("Quit") {
                NSApplication.shared.terminate(nil)
            }
            .buttonStyle(.borderless)
            .font(.caption)
            .foregroundStyle(.primary.opacity(0.8))
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
    }
}

private struct ProviderSectionView: View {
    let card: ProviderCard
    let isBusy: Bool
    let onSwitch: (AccountView) -> Void
    let onRedeemReset: (AccountView, String?) -> Void
    let onBeginCapture: () -> Void
    let onCliLogin: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 7) {
                ProviderIconView(provider: card.provider, size: 15)

                Text(Presentation.providerName(card.provider))
                    .font(.subheadline.weight(.semibold))

                Spacer()

                Menu {
                    Button("Capture Current Account…", action: onBeginCapture)
                    Button("Sign In via CLI…", action: onCliLogin)
                } label: {
                    Image(systemName: "plus")
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(.primary.opacity(0.75))
                        .frame(width: 20, height: 20)
                        .contentShape(Rectangle())
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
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
                VStack(alignment: .leading, spacing: 10) {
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
    }
}

private struct AccountRowView: View {
    let account: AccountView
    let isBusy: Bool
    let onSelect: () -> Void
    let onRedeemReset: (String?) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 8) {
                Button {
                    if !account.isActive {
                        onSelect()
                    }
                } label: {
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
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(isBusy)

                Spacer(minLength: 8)

                if account.reserveFloorPercent > 0 {
                    Text("Min \(account.reserveFloorPercent)%")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.primary.opacity(0.78))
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

                Text(Presentation.formatRemainingPercent(account.tightestRemainingPercent))
                    .font(.callout.weight(.semibold).monospacedDigit())
                    .foregroundStyle(healthColor(account.reserveHealth))
                    .frame(minWidth: 58, alignment: .trailing)
            }

            CapacityBar(
                remainingPercent: account.tightestRemainingPercent,
                reserveFloorPercent: account.reserveFloorPercent,
                health: account.reserveHealth
            )

            if !account.usage.windows.isEmpty {
                let rows = Presentation.alignedQuotaRows(from: account.usage.windows)
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(rows) { row in
                        HStack(alignment: .firstTextBaseline, spacing: 16) {
                            quotaCell(row.fiveHour)
                                .frame(maxWidth: .infinity, alignment: .leading)
                            quotaCell(row.weekly)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                }
            } else if let err = account.usage.errorMessage {
                Text(err)
                    .font(.caption)
                    .foregroundStyle(.primary.opacity(0.8))
                    .lineLimit(1)
            } else if let reset = Presentation.formatResetSummary(iso: account.nextResetAtIso) {
                Text(reset)
                    .font(.caption)
                    .foregroundStyle(.primary.opacity(0.8))
            }
        }
    }

    @ViewBuilder
    private func quotaCell(_ window: QuotaWindow?) -> some View {
        if let window {
            HStack(spacing: 4) {
                Text(window.label)
                    .font(.caption)
                    .foregroundStyle(.primary.opacity(0.88))
                    .lineLimit(1)
                Text("\(Int(window.remainingPercent.rounded()))%")
                    .font(.caption.weight(.semibold).monospacedDigit())
                    .foregroundStyle(.primary)
                if let windowReset = Presentation.formatResetSummary(iso: window.resetsAtIso) {
                    Text("· \(windowReset)")
                        .font(.caption)
                        .foregroundStyle(.primary.opacity(0.75))
                        .lineLimit(1)
                }
            }
        } else {
            Color.clear
                .frame(height: 1)
        }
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
                    .frame(height: 4)

                if remainingPercent != nil {
                    Capsule()
                        .fill(barColor)
                        .frame(width: width * fillFraction, height: 4)
                }

                if reserveFloorPercent > 0 {
                    Rectangle()
                        .fill(.primary.opacity(0.55))
                        .frame(width: 1.5, height: 8)
                        .offset(x: max(0, width * floorFraction - 0.75))
                }
            }
            .frame(maxHeight: .infinity, alignment: .center)
        }
        .frame(height: 9)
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
