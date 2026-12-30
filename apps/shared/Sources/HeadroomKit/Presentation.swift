import Foundation
import HeadroomCore

public struct PinnedBarMeter: Equatable, Sendable {
    public let provider: Provider
    public let weeklyRemaining: Double?
    public let fiveHourRemaining: Double?
    public let cautionThresholdPercent: UInt8
    public let lowThresholdPercent: UInt8
    public let level: UsageLevel

    public init(
        provider: Provider,
        weeklyRemaining: Double?,
        fiveHourRemaining: Double?,
        cautionThresholdPercent: UInt8 = 40,
        lowThresholdPercent: UInt8 = 20,
        level: UsageLevel
    ) {
        self.provider = provider
        self.weeklyRemaining = weeklyRemaining
        self.fiveHourRemaining = fiveHourRemaining
        self.cautionThresholdPercent = cautionThresholdPercent
        self.lowThresholdPercent = lowThresholdPercent
        self.level = level
    }
}

public struct AlignedQuotaRow: Equatable, Sendable, Identifiable {
    public let id: String
    public let fiveHour: QuotaWindow?
    public let weekly: QuotaWindow?

    public init(id: String, fiveHour: QuotaWindow?, weekly: QuotaWindow?) {
        self.id = id
        self.fiveHour = fiveHour
        self.weekly = weekly
    }
}

public enum Presentation {
    public static func providerName(_ provider: Provider) -> String {
        switch provider {
        case .claude:
            return "Claude"
        case .codex:
            return "Codex"
        case .antigravity:
            return "Antigravity"
        case .grokBuild:
            return "Grok Build"
        }
    }

    public static func providerGlyph(_ provider: Provider) -> String {
        switch provider {
        case .claude:
            return "C"
        case .codex:
            return "O"
        case .antigravity:
            return "A"
        case .grokBuild:
            return "G"
        }
    }

    public static func providerGuiAppName(_ provider: Provider) -> String {
        switch provider {
        case .claude:
            return "Claude"
        case .codex:
            return "ChatGPT"
        case .antigravity:
            return "Antigravity"
        case .grokBuild:
            return "Grok Build"
        }
    }

    public static func pinnedMeterText(provider: Provider, remainingPercent: Double?) -> String {
        let glyph = providerGlyph(provider)
        guard let remainingPercent else {
            return "\(glyph) --"
        }
        let clamped = max(0, min(100, Int(remainingPercent.rounded())))
        return "\(glyph) \(clamped)%"
    }

    public static func formatRemainingPercent(_ remainingPercent: Double?) -> String {
        guard let remainingPercent else {
            return "--"
        }
        let clamped = max(0, min(100, Int(remainingPercent.rounded())))
        return "\(clamped)% left"
    }

    public static func parseIsoDate(_ raw: String?) -> Date? {
        guard let raw else { return nil }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }

        let fractional = ISO8601DateFormatter()
        fractional.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let date = fractional.date(from: trimmed) {
            return date
        }

        let standard = ISO8601DateFormatter()
        standard.formatOptions = [.withInternetDateTime]
        if let date = standard.date(from: trimmed) {
            return date
        }

        let dateOnly = DateFormatter()
        dateOnly.locale = Locale(identifier: "en_US_POSIX")
        dateOnly.dateFormat = "yyyy-MM-dd"
        return dateOnly.date(from: trimmed)
    }

    public static func formatResetSummary(
        iso: String?,
        now: Date = Date(),
        timeZone: TimeZone = .current
    ) -> String? {
        guard let target = parseIsoDate(iso) else { return nil }
        let seconds = Int(target.timeIntervalSince(now))
        if seconds <= 0 {
            return "Resets soon"
        }
        if seconds < 3600 {
            let minutes = max(1, seconds / 60)
            return "Resets in \(minutes)m"
        }
        if seconds < 86_400 {
            let hours = seconds / 3600
            let minutes = (seconds % 3600) / 60
            return minutes > 0 ? "Resets in \(hours)h \(minutes)m" : "Resets in \(hours)h"
        }
        if seconds < 7 * 86_400 {
            let formatter = DateFormatter()
            formatter.locale = Locale(identifier: "en_US_POSIX")
            formatter.timeZone = timeZone
            formatter.dateFormat = "EEE h:mm a"
            return "Resets \(formatter.string(from: target))"
        }
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = timeZone
        formatter.dateFormat = "MMM d"
        return "Resets \(formatter.string(from: target))"
    }

    /// Compact short label for per-meter progress rows (`5h`, `1w`, `3P 5h`, `3P 1w`, etc.).
    public static func shortWindowLabel(for window: QuotaWindow) -> String {
        let trimmed = window.label.trimmingCharacters(in: .whitespacesAndNewlines)
        let lower = trimmed.lowercased()
        switch lower {
        case "5-hour", "5h":
            return "5h"
        case "weekly", "weekly credits":
            return "1w"
        case "monthly", "monthly pool":
            return "1m"
        case "weekly (sonnet)":
            return "1w Son"
        case "weekly (opus)":
            return "1w Op"
        case "gemini 5h":
            return "5h"
        case "gemini weekly":
            return "1w"
        case "claude/gpt 5h":
            return "3P 5h"
        case "claude/gpt weekly":
            return "3P 1w"
        default:
            return trimmed
        }
    }

    /// Returns true once a window's known reset timestamp has elapsed.
    public static func windowHasReset(_ window: QuotaWindow, now: Date = Date()) -> Bool {
        guard let target = parseIsoDate(window.resetsAtIso) else { return false }
        return target <= now
    }

    /// Returns a window's effective remaining capacity at `now`: once its reset time has passed,
    /// the rolled-over window reflects `100%` until a fresh poll arrives.
    public static func effectiveRemainingPercent(
        for window: QuotaWindow,
        now: Date = Date()
    ) -> Double {
        if windowHasReset(window, now: now) {
            return 100.0
        }
        return max(0, min(100, window.remainingPercent))
    }

    /// Formats a remaining percentage for display so non-zero sub-1% capacity never displays as
    /// `"0%"` (which is reserved for exhausted red bars).
    public static func displayPercent(for remainingPercent: Double) -> Int {
        if remainingPercent <= 0 {
            return 0
        }
        if remainingPercent < 1 {
            return 1
        }
        return min(100, Int(remainingPercent.rounded()))
    }

    /// Returns the visible fill length for a quota bar, preserving a minimum colored bump for any
    /// known percentage (including `0%` Out and low single-digit values) while keeping mid/high
    /// percentages proportional and bounded by `totalLength`.
    public static func visibleBarLength(
        remainingPercent: Double?,
        totalLength: Double,
        minimumBump: Double
    ) -> Double {
        guard let remainingPercent, totalLength > 0 else { return 0 }
        let clamped = max(0, min(100, remainingPercent))
        let proportional = totalLength * (clamped / 100.0)
        let clampedBump = max(0, min(totalLength, minimumBump))
        return min(totalLength, max(clampedBump, proportional))
    }

    /// Compact countdown matching `3h 42m` / `5d 06h` / `42m` / `<1m` / `Reset` for tabular rows.
    public static func formatCompactDuration(iso: String?, now: Date = Date()) -> String {
        guard let target = parseIsoDate(iso) else { return "--" }
        let seconds = Int(target.timeIntervalSince(now))
        if seconds <= 0 {
            return "Reset"
        }
        if seconds < 60 {
            return "<1m"
        }
        if seconds < 3600 {
            let minutes = seconds / 60
            return "\(minutes)m"
        }
        if seconds < 86_400 {
            let hours = seconds / 3600
            let minutes = (seconds % 3600) / 60
            return String(format: "%dh %02dm", hours, minutes)
        }
        let days = seconds / 86_400
        let hours = (seconds % 86_400) / 3600
        return String(format: "%dd %02dh", days, hours)
    }

    /// Evaluates an individual window's 4-tier level against the global `Caution` (yellow) and
    /// `Low` (orange) thresholds, with `Out` (red) reserved for `0%` remaining.
    public static func windowLevel(
        remainingPercent: Double,
        cautionThreshold: UInt8,
        lowThreshold: UInt8
    ) -> UsageLevel {
        let clampedCaution = max(2, min(95, Int(cautionThreshold)))
        let clampedLow = max(1, min(clampedCaution - 1, Int(lowThreshold)))
        if remainingPercent <= 0 {
            return .out
        }
        if remainingPercent <= Double(clampedLow) {
            return .low
        }
        if remainingPercent <= Double(clampedCaution) {
            return .caution
        }
        return .healthy
    }

    /// Builds dual-bar menu bar meter data (`1w` first/left, `5h` second/right) from an active account.
    public static func pinnedBarMeter(
        provider: Provider,
        account: AccountView?,
        level: UsageLevel,
        cautionThresholdPercent: UInt8 = 40,
        lowThresholdPercent: UInt8 = 20,
        now: Date = Date()
    ) -> PinnedBarMeter {
        guard let account else {
            return PinnedBarMeter(
                provider: provider,
                weeklyRemaining: nil,
                fiveHourRemaining: nil,
                cautionThresholdPercent: cautionThresholdPercent,
                lowThresholdPercent: lowThresholdPercent,
                level: level
            )
        }
        let weeklyMin = account.usage.windows
            .filter { $0.kind != .fiveHour }
            .map { effectiveRemainingPercent(for: $0, now: now) }
            .min()
        let fiveHourMin = account.usage.windows
            .filter { $0.kind == .fiveHour }
            .map { effectiveRemainingPercent(for: $0, now: now) }
            .min()
        let resolvedWeekly =
            weeklyMin ?? (fiveHourMin == nil ? account.tightestRemainingPercent : nil)
        return PinnedBarMeter(
            provider: provider,
            weeklyRemaining: resolvedWeekly,
            fiveHourRemaining: fiveHourMin,
            cautionThresholdPercent: cautionThresholdPercent,
            lowThresholdPercent: lowThresholdPercent,
            level: level
        )
    }

    /// Orders quota windows deterministically by group with `1w`/`1m` ALWAYS before `5h`.
    public static func orderedWindows(from windows: [QuotaWindow]) -> [QuotaWindow] {
        var result: [QuotaWindow] = []
        for row in alignedQuotaRows(from: windows) {
            if let longWin = row.weekly {
                result.append(longWin)
            }
            if let shortWin = row.fiveHour {
                result.append(shortWin)
            }
        }
        return result
    }

    /// Pairs quota windows into consistent `[5-hour | Weekly/Monthly]` rows so short-term
    /// and weekly limits always sit in the exact same horizontal column across all providers.
    public static func alignedQuotaRows(from windows: [QuotaWindow]) -> [AlignedQuotaRow] {
        var order: [String] = []
        var fiveHourByKey: [String: QuotaWindow] = [:]
        var weeklyByKey: [String: QuotaWindow] = [:]
        var extras: [AlignedQuotaRow] = []

        for window in windows {
            let groupKey = quotaGroupKey(for: window)
            switch window.kind {
            case .fiveHour:
                if !order.contains(groupKey) {
                    order.append(groupKey)
                }
                if fiveHourByKey[groupKey] == nil {
                    fiveHourByKey[groupKey] = window
                } else {
                    extras.append(AlignedQuotaRow(id: window.id, fiveHour: window, weekly: nil))
                }
            case .weekly, .monthly, .custom:
                if !order.contains(groupKey) {
                    order.append(groupKey)
                }
                if weeklyByKey[groupKey] == nil {
                    weeklyByKey[groupKey] = window
                } else {
                    extras.append(AlignedQuotaRow(id: window.id, fiveHour: nil, weekly: window))
                }
            }
        }

        var rows = order.map { key in
            AlignedQuotaRow(
                id: "row-\(key)",
                fiveHour: fiveHourByKey[key],
                weekly: weeklyByKey[key]
            )
        }
        rows.append(contentsOf: extras)
        return rows
    }

    private static func quotaGroupKey(for window: QuotaWindow) -> String {
        let lower = window.label.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let suffixes = [
            " weekly", " 5h", " 5-hour", " credits", " pool", " monthly",
        ]
        var base = lower
        for suffix in suffixes where base.hasSuffix(suffix) {
            base = String(base.dropLast(suffix.count)).trimmingCharacters(in: .whitespaces)
        }
        if base == "5-hour" || base == "5h" || base == "weekly" || base == "monthly"
            || base.isEmpty
        {
            return "default"
        }
        return base
    }
}
