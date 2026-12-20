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

            if let warningText = activeWarningMessage {
                Divider()
                warningFooter(text: warningText, isError: model.lastErrorMessage != nil)
            }
        }
        .frame(width: 380)
        .fixedSize(horizontal: false, vertical: true)
        .onAppear {
            model.reloadDashboard()
            model.markMessagesSeen()
        }
        .onChange(of: activeWarningMessage) { _, newVal in
            if newVal != nil {
                model.markMessagesSeen()
            }
        }
    }

    private var activeWarningMessage: String? {
        if let err = model.lastErrorMessage, !err.isEmpty {
            return err
        }
        if let banner = model.lastBannerMessage, !banner.isEmpty {
            return banner
        }
        return nil
    }

    private var headerBar: some View {
        HStack(spacing: 10) {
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

            Button {
                NSApplication.shared.terminate(nil)
            } label: {
                Image(systemName: "power")
            }
            .buttonStyle(.borderless)
            .help("Quit AI Swap")
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 9)
    }

    private func warningFooter(text: String, isError: Bool) -> some View {
        HStack(spacing: 6) {
            Image(
                systemName: isError
                    ? "exclamationmark.triangle.fill" : "info.circle.fill"
            )
            .font(.caption)
            .foregroundStyle(isError ? .red : .orange)

            Text(text)
                .font(.caption)
                .foregroundStyle(isError ? .red : .primary.opacity(0.88))
                .lineLimit(2)

            Spacer(minLength: 4)

            Button {
                model.dismissMessages()
            } label: {
                Image(systemName: "xmark")
                    .font(.caption2)
                    .foregroundStyle(.primary.opacity(0.7))
            }
            .buttonStyle(.borderless)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
    }

    private func forceQuitBanner(_ pending: PendingForceQuit) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Label(
                "\(pending.appName) did not quit cleanly",
                systemImage: "exclamationmark.triangle.fill"
            )
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(.orange)

            Text(
                "Switch to '\(pending.accountLabel)' aborted safely. Close open dialogs or force quit."
            )
            .font(.caption)
            .foregroundStyle(.primary.opacity(0.8))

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
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
    }

    private func busyRexBanner(_ panes: [RexPaneInfo]) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text("Busy Rex CLI Panes (\(panes.count))")
                .font(.caption.weight(.semibold))
                .foregroundStyle(.primary.opacity(0.8))

            ForEach(panes, id: \.blockId) { pane in
                HStack(spacing: 8) {
                    Text("\(pane.cliName) · \(pane.sessionLabel)")
                        .font(.caption.weight(.medium))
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
                Text("Capture saved Claude, Codex, Antigravity & Grok Build logins.")
                    .font(.caption)
                    .foregroundStyle(.primary.opacity(0.78))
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
        VStack(alignment: .leading, spacing: 8) {
            Text("Save current \(Presentation.providerName(provider)) login")
                .font(.subheadline.weight(.semibold))

            TextField("Slot name (e.g. Personal, Work)", text: $captureLabel)
                .textFieldStyle(.roundedBorder)

            HStack {
                Stepper("Min \(captureFloor)%", value: $captureFloor, in: 0...95, step: 5)
                    .font(.caption.monospacedDigit())
                    .controlSize(.small)

                Spacer()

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
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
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
        VStack(alignment: .leading, spacing: 7) {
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
                        .foregroundStyle(.primary.opacity(0.75))
                    Spacer()
                    Button("Capture Current", action: onBeginCapture)
                        .controlSize(.mini)
                }
            } else {
                VStack(alignment: .leading, spacing: 9) {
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
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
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
                            .truncationMode(.middle)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(isBusy)

                Spacer(minLength: 6)

                if account.reserveFloorPercent > 0 {
                    Text("\(account.reserveFloorPercent)% min")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.primary.opacity(0.78))
                        .fixedSize()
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
                        HStack(spacing: 3) {
                            Text("Reset (\(account.usage.availableResetsCount))")
                                .font(.system(size: 10, weight: .medium).monospacedDigit())
                            Image(systemName: "chevron.down")
                                .font(.system(size: 7.5, weight: .semibold))
                                .foregroundStyle(.primary.opacity(0.7))
                        }
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(
                            .primary.opacity(0.08),
                            in: RoundedRectangle(cornerRadius: 4, style: .continuous)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 4, style: .continuous)
                                .strokeBorder(.primary.opacity(0.18), lineWidth: 0.5)
                        )
                    }
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                    .fixedSize()
                }
            }

            let ordered = Presentation.orderedWindows(from: account.usage.windows)
            if !ordered.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(ordered, id: \.id) { window in
                        MeterRowView(
                            window: window,
                            reserveFloorPercent: account.reserveFloorPercent
                        )
                    }
                }
            } else if let err = account.usage.errorMessage {
                Text(err)
                    .font(.caption)
                    .foregroundStyle(.primary.opacity(0.78))
                    .lineLimit(1)
            } else {
                Text("No usage data yet")
                    .font(.caption)
                    .foregroundStyle(.primary.opacity(0.72))
            }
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
}

private struct MeterRowView: View {
    let window: QuotaWindow
    let reserveFloorPercent: UInt8

    var body: some View {
        let health = Presentation.windowHealth(
            remainingPercent: window.remainingPercent,
            floorPercent: reserveFloorPercent
        )
        let pct = max(0, min(100, Int(window.remainingPercent.rounded())))
        let countdown = Presentation.formatCompactDuration(iso: window.resetsAtIso)

        HStack(spacing: 8) {
            Text(Presentation.shortWindowLabel(for: window))
                .font(.caption.monospacedDigit())
                .foregroundStyle(.primary.opacity(0.88))
                .frame(width: 44, alignment: .leading)
                .lineLimit(1)

            CapacityBar(
                remainingPercent: window.remainingPercent,
                reserveFloorPercent: reserveFloorPercent,
                health: health
            )

            Text("\(pct)%")
                .font(.caption.weight(.semibold).monospacedDigit())
                .foregroundStyle(percentColor(health))
                .frame(width: 34, alignment: .trailing)

            Text(countdown)
                .font(.caption.monospacedDigit())
                .foregroundStyle(.primary.opacity(0.8))
                .frame(width: 48, alignment: .trailing)
                .lineLimit(1)
        }
    }

    private func percentColor(_ health: ReserveHealth) -> Color {
        switch health {
        case .healthy, .unknown:
            return .primary
        case .approaching:
            return .orange
        case .breached:
            return .red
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
                    .fill(.primary.opacity(0.18))
                    .frame(height: 5)

                if remainingPercent != nil {
                    let fillWidth = width * fillFraction
                    let visibleWidth = (health == .breached) ? max(4, fillWidth) : fillWidth
                    Capsule()
                        .fill(barColor)
                        .frame(width: min(width, visibleWidth), height: 5)
                }

                if reserveFloorPercent > 0 {
                    Rectangle()
                        .fill(.primary.opacity(0.75))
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
