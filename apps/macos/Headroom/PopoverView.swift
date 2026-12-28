import AppModels
import HeadroomCore
import HeadroomKit
import SwiftUI

struct PopoverView: View {
    let model: AppModel
    @Environment(\.openWindow) private var openWindow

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

                TimelineView(.periodic(from: .now, by: 30)) { context in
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
                            cautionThreshold: model.snapshot.settings.cautionThresholdPercent,
                            lowThreshold: model.snapshot.settings.lowThresholdPercent,
                            now: context.date,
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
                            onAddAccount: {
                                Task {
                                    await model.addAccount(provider: card.provider)
                                }
                            }
                        )
                        .padding(.horizontal, 14)
                        .padding(.vertical, 10)
                    }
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
            model.popoverDidOpen()
        }
        .onDisappear {
            model.popoverDidClose()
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
            HStack(spacing: 7) {
                Image(nsImage: NSApp.applicationIconImage)
                    .resizable()
                    .interpolation(.high)
                    .aspectRatio(contentMode: .fit)
                    .frame(width: 18, height: 18)
                    .offset(y: 1)

                Text("HEADROOM")
                    .font(.system(size: 12, weight: .bold, design: .monospaced))
                    .tracking(1.6)
                    .foregroundStyle(.primary)

                if model.isDevBuild {
                    Text("DEV")
                        .font(.system(size: 9, weight: .semibold, design: .monospaced))
                        .tracking(0.8)
                        .foregroundStyle(.secondary)
                }
            }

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
            .help(model.isDevBuild ? "Quit Headroom Dev" : "Quit Headroom")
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
                "\(pending.actionDescription) aborted safely. Close open dialogs or force quit."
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
}

private struct ProviderSectionView: View {
    let card: ProviderCard
    let cautionThreshold: UInt8
    let lowThreshold: UInt8
    let now: Date
    let isBusy: Bool
    let onSwitch: (AccountView) -> Void
    let onRedeemReset: (AccountView, String?) -> Void
    let onAddAccount: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack(spacing: 7) {
                ProviderIconView(provider: card.provider, size: 15)

                Text(Presentation.providerName(card.provider))
                    .font(.subheadline.weight(.semibold))

                Spacer()

                Button(action: onAddAccount) {
                    Image(systemName: "plus")
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(.primary.opacity(0.75))
                        .frame(width: 20, height: 20)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.borderless)
                .help("Park current account and sign in to a new one")
                .disabled(isBusy)
            }

            if card.accounts.isEmpty {
                HStack {
                    Text("No accounts enrolled")
                        .font(.caption)
                        .foregroundStyle(.primary.opacity(0.75))
                    Spacer()
                    Button("Add Account", action: onAddAccount)
                        .controlSize(.mini)
                        .disabled(isBusy)
                }
            } else {
                VStack(alignment: .leading, spacing: 9) {
                    ForEach(card.accounts, id: \.id) { acct in
                        AccountRowView(
                            account: acct,
                            cautionThreshold: cautionThreshold,
                            lowThreshold: lowThreshold,
                            now: now,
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
    private static let indicatorWidth: CGFloat = 14
    private static let indicatorSpacing: CGFloat = 6
    private static let contentIndent: CGFloat = indicatorWidth + indicatorSpacing

    @Environment(\.colorScheme) private var colorScheme

    let account: AccountView
    let cautionThreshold: UInt8
    let lowThreshold: UInt8
    let now: Date
    let isBusy: Bool
    let onSelect: () -> Void
    let onRedeemReset: (String?) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: Self.indicatorSpacing) {
                Button {
                    if !account.isActive {
                        onSelect()
                    }
                } label: {
                    HStack(spacing: Self.indicatorSpacing) {
                        Group {
                            if account.isActive {
                                ZStack {
                                    Circle()
                                        .fill(colorScheme == .dark ? Color.white : Color.primary)
                                    Image(systemName: "checkmark")
                                        .font(.system(size: 7.5, weight: .bold))
                                        .foregroundStyle(
                                            colorScheme == .dark ? Color.black : Color.white
                                        )
                                }
                                .frame(width: 13, height: 13)
                            } else {
                                Circle()
                                    .stroke(Color.secondary, lineWidth: 1.25)
                                    .frame(width: 12, height: 12)
                            }
                        }
                        .frame(width: Self.indicatorWidth, alignment: .center)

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

                if let staleTag = staleStatusTag {
                    Text(staleTag)
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        .help(account.usage.errorMessage ?? "Showing cached usage")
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
                        Text("Reset (\(account.usage.availableResetsCount))")
                            .monospacedDigit()
                    }
                    .menuStyle(.button)
                    .buttonStyle(.bordered)
                    .controlSize(.mini)
                    .menuIndicator(.hidden)
                    .fixedSize()
                }
            }

            let ordered = Presentation.orderedWindows(from: account.usage.windows)
            Group {
                if !ordered.isEmpty {
                    VStack(alignment: .leading, spacing: 4) {
                        ForEach(ordered, id: \.id) { window in
                            MeterRowView(
                                window: window,
                                cautionThreshold: cautionThreshold,
                                lowThreshold: lowThreshold,
                                now: now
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
            .padding(.leading, Self.contentIndent)
        }
    }

    private var staleStatusTag: String? {
        guard !account.usage.windows.isEmpty else { return nil }
        switch account.usage.status {
        case .ok, .unavailable:
            return nil
        case .cached:
            return "Cached"
        case .rateLimited:
            return "429"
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
    let cautionThreshold: UInt8
    let lowThreshold: UInt8
    let now: Date

    var body: some View {
        let effectiveRemaining = Presentation.effectiveRemainingPercent(for: window, now: now)
        let level = Presentation.windowLevel(
            remainingPercent: effectiveRemaining,
            cautionThreshold: cautionThreshold,
            lowThreshold: lowThreshold
        )
        let pct = Presentation.displayPercent(for: effectiveRemaining)
        let countdown = Presentation.formatCompactDuration(iso: window.resetsAtIso, now: now)

        HStack(spacing: 8) {
            Text(Presentation.shortWindowLabel(for: window))
                .font(.caption.monospacedDigit())
                .foregroundStyle(.primary.opacity(0.88))
                .frame(width: 44, alignment: .leading)
                .lineLimit(1)

            CapacityBar(
                remainingPercent: effectiveRemaining,
                level: level
            )

            Text("\(pct)%")
                .font(.caption.weight(.semibold).monospacedDigit())
                .foregroundStyle(percentColor(level))
                .frame(width: 34, alignment: .trailing)

            Text(countdown)
                .font(.caption.monospacedDigit())
                .foregroundStyle(.primary.opacity(0.8))
                .frame(width: 48, alignment: .trailing)
                .lineLimit(1)
        }
    }

    private func percentColor(_ level: UsageLevel) -> Color {
        switch level {
        case .healthy, .caution, .unknown:
            return .primary
        case .low:
            return .orange
        case .out:
            return .red
        }
    }
}

private struct CapacityBar: View {
    let remainingPercent: Double?
    let level: UsageLevel

    var body: some View {
        GeometryReader { geo in
            let width = geo.size.width
            let fillFraction = max(0, min(1, (remainingPercent ?? 0) / 100.0))

            ZStack(alignment: .leading) {
                Capsule()
                    .fill(.primary.opacity(0.18))
                    .frame(height: 5)

                if remainingPercent != nil {
                    let fillWidth = width * fillFraction
                    let visibleWidth = (level == .out) ? max(4, fillWidth) : fillWidth
                    Capsule()
                        .fill(barColor)
                        .frame(width: min(width, visibleWidth), height: 5)
                }
            }
            .frame(maxHeight: .infinity, alignment: .center)
        }
        .frame(height: 10)
    }

    private var barColor: Color {
        switch level {
        case .healthy:
            return .green
        case .caution:
            return .yellow
        case .low:
            return .orange
        case .out:
            return .red
        case .unknown:
            return .secondary
        }
    }
}
