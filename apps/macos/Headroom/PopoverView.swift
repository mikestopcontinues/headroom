import AppModels
import HeadroomCore
import HeadroomKit
import SwiftUI

struct PopoverView: View {
    let model: AppModel
    @Environment(\.openWindow) private var openWindow
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var sectionDividerOpacity: Double {
        colorSchemeContrast == .increased ? 0.42 : 0.20
    }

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
                                .fill(Color.primary.opacity(sectionDividerOpacity))
                                .frame(height: 1)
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
                            onRefreshProvider: {
                                Task {
                                    await model.refreshUsage(provider: card.provider, force: true)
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
                    .transition(.opacity)
            }
        }
        .animation(
            reduceMotion ? nil : .easeOut(duration: 0.15),
            value: activeWarningMessage != nil
        )
        .animation(
            reduceMotion ? nil : .easeOut(duration: 0.15),
            value: model.pendingForceQuit != nil
        )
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
        HStack(spacing: 4) {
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
                        .scaleEffect(0.68)
                } else {
                    Image(systemName: "arrow.clockwise")
                        .font(.system(size: 12, weight: .medium))
                }
            }
            .buttonStyle(HoverIconButtonStyle())
            .accessibilityLabel("Refresh usage")
            .help("Refresh usage now (⌘R)")
            .keyboardShortcut("r", modifiers: .command)
            .disabled(model.isRefreshing)

            Button {
                openWindow(id: Navigation.settingsID)
                NSApp.activate(ignoringOtherApps: true)
            } label: {
                Image(systemName: "gearshape")
                    .font(.system(size: 12, weight: .medium))
            }
            .buttonStyle(HoverIconButtonStyle())
            .accessibilityLabel("Settings")
            .help("Settings (⌘,)")
            .keyboardShortcut(",", modifiers: .command)

            Button {
                NSApplication.shared.terminate(nil)
            } label: {
                Image(systemName: "power")
                    .font(.system(size: 12, weight: .medium))
            }
            .buttonStyle(HoverIconButtonStyle())
            .accessibilityLabel(model.isDevBuild ? "Quit Headroom Dev" : "Quit Headroom")
            .help(model.isDevBuild ? "Quit Headroom Dev (⌘Q)" : "Quit Headroom (⌘Q)")
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
    }

    private func warningFooter(text: String, isError: Bool) -> some View {
        let alertColor = ThemeColors.systemColor(
            isError ? .systemRed : .systemOrange,
            colorScheme: colorScheme,
            contrast: colorSchemeContrast
        )
        return HStack(spacing: 6) {
            Image(
                systemName: isError
                    ? "exclamationmark.triangle.fill" : "info.circle.fill"
            )
            .font(.caption)
            .foregroundStyle(alertColor)

            Text(text)
                .font(.caption)
                .foregroundStyle(isError ? alertColor : Color.primary.opacity(0.88))
                .lineLimit(2)

            Spacer(minLength: 4)

            Button {
                model.dismissMessages()
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 10, weight: .semibold))
            }
            .buttonStyle(HoverIconButtonStyle(size: 18))
            .accessibilityLabel("Dismiss message")
            .help("Dismiss")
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
            .foregroundStyle(
                ThemeColors.systemColor(
                    .systemOrange,
                    colorScheme: colorScheme,
                    contrast: colorSchemeContrast
                )
            )

            Text(
                "\(pending.actionDescription) aborted safely. Close open dialogs or force quit."
            )
            .font(.caption)
            .foregroundStyle(Color.primary.opacity(0.82))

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
                .foregroundStyle(Color.primary.opacity(0.82))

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
    let onRefreshProvider: () -> Void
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
                        .font(.system(size: 12, weight: .semibold))
                }
                .buttonStyle(HoverIconButtonStyle(size: 22))
                .accessibilityLabel("Add \(Presentation.providerName(card.provider)) account")
                .help("Park current account and sign in to a new one")
                .disabled(isBusy)
            }

            if card.accounts.isEmpty {
                HStack {
                    Text("No accounts enrolled")
                        .font(.caption)
                        .foregroundStyle(Color.primary.opacity(0.75))
                    Spacer()
                    Button("Add Account", action: onAddAccount)
                        .controlSize(.mini)
                        .disabled(isBusy)
                }
            } else {
                let labelWidth = Self.meterLabelWidth(for: card)
                VStack(alignment: .leading, spacing: 9) {
                    ForEach(card.accounts, id: \.id) { acct in
                        AccountRowView(
                            account: acct,
                            cautionThreshold: cautionThreshold,
                            lowThreshold: lowThreshold,
                            labelWidth: labelWidth,
                            now: now,
                            isBusy: isBusy,
                            onSelect: { onSwitch(acct) },
                            onRefreshProvider: onRefreshProvider,
                            onRedeemReset: { creditId in onRedeemReset(acct, creditId) }
                        )
                    }
                }
            }
        }
    }

    private static func meterLabelWidth(for card: ProviderCard) -> CGFloat {
        let maxChars =
            card.accounts
            .flatMap { $0.usage.windows }
            .map { Presentation.shortWindowLabel(for: $0).count }
            .max() ?? 2
        if maxChars <= 2 {
            return 20
        }
        if maxChars <= 5 {
            return 34
        }
        return 40
    }
}

private struct AccountRowView: View {
    private static let indicatorWidth: CGFloat = 14
    private static let indicatorSpacing: CGFloat = 6
    private static let contentIndent: CGFloat = indicatorWidth + indicatorSpacing

    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var isSelectHovered = false

    let account: AccountView
    let cautionThreshold: UInt8
    let lowThreshold: UInt8
    let labelWidth: CGFloat
    let now: Date
    let isBusy: Bool
    let onSelect: () -> Void
    let onRefreshProvider: () -> Void
    let onRedeemReset: (String?) -> Void

    var body: some View {
        let canSelect = !account.isActive && !isBusy
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: Self.indicatorSpacing) {
                Button {
                    if canSelect {
                        onSelect()
                    }
                } label: {
                    HStack(spacing: Self.indicatorSpacing) {
                        Group {
                            if account.isActive {
                                ZStack {
                                    Circle()
                                        .fill(colorScheme == .dark ? Color.white : Color.black)
                                    Image(systemName: "checkmark")
                                        .font(.system(size: 7.5, weight: .bold))
                                        .foregroundStyle(
                                            colorScheme == .dark ? Color.black : Color.white
                                        )
                                }
                                .frame(width: 13, height: 13)
                            } else {
                                ZStack {
                                    Circle()
                                        .fill(
                                            Color.primary.opacity(
                                                canSelect && isSelectHovered ? 0.12 : 0
                                            )
                                        )
                                    Circle()
                                        .stroke(
                                            canSelect && isSelectHovered
                                                ? Color.primary.opacity(0.88)
                                                : Color.secondary.opacity(0.85),
                                            lineWidth: 1.25
                                        )
                                    if canSelect && isSelectHovered {
                                        Image(systemName: "checkmark")
                                            .font(.system(size: 7, weight: .bold))
                                            .foregroundStyle(Color.primary.opacity(0.55))
                                            .transition(.opacity)
                                    }
                                }
                                .frame(width: 13, height: 13)
                                .animation(
                                    reduceMotion ? nil : .easeOut(duration: 0.12),
                                    value: isSelectHovered
                                )
                            }
                        }
                        .frame(width: Self.indicatorWidth, alignment: .center)

                        Text(account.label)
                            .font(.callout)
                            .lineLimit(1)
                            .truncationMode(.middle)
                    }
                    .padding(.horizontal, 5)
                    .padding(.vertical, 2)
                    .contentShape(RoundedRectangle(cornerRadius: 5, style: .continuous))
                }
                .buttonStyle(
                    AccountSelectButtonStyle(isInteractive: canSelect, isHovered: isSelectHovered)
                )
                .padding(.horizontal, -5)
                .padding(.vertical, -2)
                .onHover { hovering in
                    isSelectHovered = hovering
                }
                .accessibilityLabel(
                    account.isActive
                        ? "\(account.label), active account"
                        : "Switch to \(account.label)"
                )
                .accessibilityAddTraits(account.isActive ? .isSelected : [])
                .help(canSelect ? "Switch to \(account.label)" : account.label)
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
                                labelWidth: labelWidth,
                                now: now
                            )
                        }
                    }
                } else if let err = account.usage.errorMessage {
                    Text(err)
                        .font(.caption)
                        .foregroundStyle(Color.primary.opacity(0.78))
                        .lineLimit(1)
                        .help(err)
                } else {
                    Text("No usage data yet")
                        .font(.caption)
                        .foregroundStyle(Color.primary.opacity(0.72))
                }
            }
            .padding(.leading, Self.contentIndent)
        }
        .contextMenu {
            if !account.isActive {
                Button("Switch to \(account.label)") {
                    onSelect()
                }
                .disabled(isBusy)
            }
            Button("Refresh \(Presentation.providerName(account.provider))") {
                onRefreshProvider()
            }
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
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    let window: QuotaWindow
    let cautionThreshold: UInt8
    let lowThreshold: UInt8
    let labelWidth: CGFloat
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

        HStack(spacing: 6) {
            HStack(spacing: 4) {
                Text(Presentation.shortWindowLabel(for: window))
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(Color.primary.opacity(0.88))
                    .frame(width: labelWidth, alignment: .leading)
                    .lineLimit(1)

                CapacityBar(
                    remainingPercent: effectiveRemaining,
                    level: level
                )
            }

            Text("\(pct)%")
                .font(.caption.weight(.semibold).monospacedDigit())
                .foregroundStyle(percentColor(level))
                .frame(width: 34, alignment: .trailing)

            Text(countdown)
                .font(.caption.monospacedDigit())
                .foregroundStyle(Color.primary.opacity(0.8))
                .frame(width: 48, alignment: .trailing)
                .lineLimit(1)
        }
        .help(meterTooltip(pct: pct))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(meterTooltip(pct: pct))
    }

    private func meterTooltip(pct: Int) -> String {
        if Presentation.windowHasReset(window, now: now) {
            return "\(window.label): \(pct)% left · Reset"
        }
        if let summary = Presentation.formatResetSummary(iso: window.resetsAtIso, now: now) {
            return "\(window.label): \(pct)% left · \(summary)"
        }
        return "\(window.label): \(pct)% left"
    }

    private func percentColor(_ level: UsageLevel) -> Color {
        switch level {
        case .healthy, .caution, .unknown:
            return .primary
        case .low, .out:
            return ThemeColors.meterColor(
                for: level,
                colorScheme: colorScheme,
                contrast: colorSchemeContrast
            )
        }
    }
}

private struct CapacityBar: View {
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.colorSchemeContrast) private var colorSchemeContrast

    let remainingPercent: Double?
    let level: UsageLevel

    private var trackOpacity: Double {
        colorSchemeContrast == .increased ? 0.30 : 0.18
    }

    var body: some View {
        GeometryReader { geo in
            let width = geo.size.width
            let visibleWidth = CGFloat(
                Presentation.visibleBarLength(
                    remainingPercent: remainingPercent,
                    totalLength: Double(width),
                    minimumBump: 5
                )
            )

            ZStack(alignment: .leading) {
                Capsule()
                    .fill(Color.primary.opacity(trackOpacity))
                    .frame(height: 5)

                if visibleWidth > 0 {
                    Capsule()
                        .fill(barColor)
                        .frame(width: visibleWidth, height: 5)
                        .animation(
                            reduceMotion ? nil : .spring(duration: 0.3, bounce: 0),
                            value: visibleWidth
                        )
                        .animation(.easeOut(duration: 0.15), value: level)
                }
            }
            .frame(maxHeight: .infinity, alignment: .center)
        }
        .frame(height: 10)
    }

    private var barColor: Color {
        ThemeColors.meterColor(
            for: level,
            colorScheme: colorScheme,
            contrast: colorSchemeContrast
        )
    }
}

private struct HoverIconButtonStyle: ButtonStyle {
    var size: CGFloat = 22
    @State private var isHovered = false
    @Environment(\.isEnabled) private var isEnabled
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func makeBody(configuration: Configuration) -> some View {
        let active = isEnabled && (isHovered || configuration.isPressed)
        configuration.label
            .foregroundStyle(
                Color.primary.opacity(!isEnabled ? 0.35 : (active ? 1.0 : 0.72))
            )
            .frame(width: size, height: size)
            .background(
                RoundedRectangle(cornerRadius: 5, style: .continuous)
                    .fill(backgroundFill(isPressed: configuration.isPressed))
            )
            .scaleEffect(isEnabled && configuration.isPressed && !reduceMotion ? 0.96 : 1.0)
            .contentShape(RoundedRectangle(cornerRadius: 5, style: .continuous))
            .onHover { hovering in
                isHovered = hovering
            }
            .animation(.easeOut(duration: 0.12), value: isHovered)
            .animation(
                reduceMotion ? nil : .easeOut(duration: 0.08),
                value: configuration.isPressed
            )
    }

    private func backgroundFill(isPressed: Bool) -> Color {
        guard isEnabled else { return .clear }
        if isPressed {
            return Color.primary.opacity(0.18)
        }
        if isHovered {
            return Color.primary.opacity(0.10)
        }
        return .clear
    }
}

private struct AccountSelectButtonStyle: ButtonStyle {
    let isInteractive: Bool
    let isHovered: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .background(
                RoundedRectangle(cornerRadius: 5, style: .continuous)
                    .fill(backgroundFill(isPressed: configuration.isPressed))
            )
            .scaleEffect(
                isInteractive && configuration.isPressed && !reduceMotion ? 0.985 : 1.0,
                anchor: .leading
            )
            .animation(.easeOut(duration: 0.12), value: isHovered)
            .animation(
                reduceMotion ? nil : .easeOut(duration: 0.08),
                value: configuration.isPressed
            )
    }

    private func backgroundFill(isPressed: Bool) -> Color {
        guard isInteractive else { return .clear }
        if isPressed {
            return Color.primary.opacity(0.15)
        }
        if isHovered {
            return Color.primary.opacity(0.08)
        }
        return .clear
    }
}
