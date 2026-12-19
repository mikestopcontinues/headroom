import AiSwapCore
import Foundation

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

    public static func reserveAlertTitle(_ alert: ReserveAlert) -> String {
        let provider = providerName(alert.provider)
        let rem = max(0, min(100, Int(alert.remainingPercent.rounded())))
        return "\(provider) (\(alert.accountLabel)) at \(rem)% left"
    }

    public static func reserveAlertBody(_ alert: ReserveAlert) -> String {
        if let fallback = alert.fallbackAccountLabel {
            return "Hit your \(alert.reserveFloorPercent)% personal reserve floor. "
                + "Switch to \(fallback) to protect personal capacity."
        }
        return "Hit your \(alert.reserveFloorPercent)% personal reserve floor. "
            + "Switch accounts to retain personal capacity."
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
