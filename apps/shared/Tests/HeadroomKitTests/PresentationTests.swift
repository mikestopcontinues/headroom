import Foundation
import HeadroomCore
import HeadroomKit
import Testing

@Test func pinnedMeterFormatsGlyphAndClampedPercent() {
    #expect(Presentation.pinnedMeterText(provider: .claude, remainingPercent: 78.4) == "C 78%")
    #expect(Presentation.pinnedMeterText(provider: .codex, remainingPercent: 100.0) == "O 100%")
    #expect(Presentation.pinnedMeterText(provider: .antigravity, remainingPercent: nil) == "A --")
    #expect(Presentation.pinnedMeterText(provider: .grokBuild, remainingPercent: -5.0) == "G 0%")
}

@Test func resetSummaryFormatsRelativeAndCalendarWindows() {
    let now = Presentation.parseIsoDate("2026-12-19T12:00:00Z")!
    let utc = TimeZone(secondsFromGMT: 0)!

    #expect(
        Presentation.formatResetSummary(iso: "2026-12-19T12:35:00Z", now: now, timeZone: utc)
            == "Resets in 35m"
    )
    #expect(
        Presentation.formatResetSummary(iso: "2026-12-19T14:15:00Z", now: now, timeZone: utc)
            == "Resets in 2h 15m"
    )
    #expect(
        Presentation.formatResetSummary(iso: "2026-12-22T15:00:00Z", now: now, timeZone: utc)
            == "Resets Tue 3:00 PM"
    )
    #expect(
        Presentation.formatResetSummary(iso: "2026-12-30T15:00:00Z", now: now, timeZone: utc)
            == "Resets Dec 30"
    )
}

@Test func reserveAlertCopyIncludesFallbackSuggestionWhenAvailable() {
    let alert = ReserveAlert(
        provider: .claude,
        accountId: "claude-personal",
        accountLabel: "Personal",
        remainingPercent: 19.6,
        reserveFloorPercent: 20,
        resetAtIso: "2026-12-20T00:00:00Z",
        fallbackAccountId: "claude-work",
        fallbackAccountLabel: "Work"
    )
    #expect(Presentation.reserveAlertTitle(alert) == "Claude (Personal) at 20% left")
    #expect(Presentation.reserveAlertBody(alert).contains("Switch to Work"))
}

@Test func alignedQuotaRowsPlaceFiveHourLeftAndWeeklyRightConsistently() {
    let agyWindows = [
        QuotaWindow(
            id: "gemini-weekly",
            label: "Gemini Weekly",
            kind: .weekly,
            remainingPercent: 96,
            resetsAtIso: nil
        ),
        QuotaWindow(
            id: "gemini-5h",
            label: "Gemini 5h",
            kind: .fiveHour,
            remainingPercent: 86,
            resetsAtIso: nil
        ),
        QuotaWindow(
            id: "3p-weekly",
            label: "Claude/GPT Weekly",
            kind: .weekly,
            remainingPercent: 100,
            resetsAtIso: nil
        ),
        QuotaWindow(
            id: "3p-5h",
            label: "Claude/GPT 5h",
            kind: .fiveHour,
            remainingPercent: 100,
            resetsAtIso: nil
        ),
    ]
    let rows = Presentation.alignedQuotaRows(from: agyWindows)
    #expect(rows.count == 2)
    #expect(rows[0].fiveHour?.id == "gemini-5h")
    #expect(rows[0].weekly?.id == "gemini-weekly")
    #expect(rows[1].fiveHour?.id == "3p-5h")
    #expect(rows[1].weekly?.id == "3p-weekly")

    let grokOnlyWeekly = [
        QuotaWindow(
            id: "grok-weekly",
            label: "Weekly Credits",
            kind: .weekly,
            remainingPercent: 40,
            resetsAtIso: nil
        )
    ]
    let grokRows = Presentation.alignedQuotaRows(from: grokOnlyWeekly)
    #expect(grokRows.count == 1)
    #expect(grokRows[0].fiveHour == nil)
    #expect(grokRows[0].weekly?.id == "grok-weekly")
}

@Test func compactDurationAndShortLabelsMatchMeterFormat() {
    let now = Presentation.parseIsoDate("2026-12-19T12:00:00Z")!
    #expect(Presentation.formatCompactDuration(iso: "2026-12-19T12:42:00Z", now: now) == "42m")
    #expect(Presentation.formatCompactDuration(iso: "2026-12-19T15:42:00Z", now: now) == "3h 42m")
    #expect(Presentation.formatCompactDuration(iso: "2026-12-24T18:00:00Z", now: now) == "5d 06h")
    #expect(Presentation.formatCompactDuration(iso: nil, now: now) == "--")

    let win5h = QuotaWindow(
        id: "5h",
        label: "5-hour",
        kind: .fiveHour,
        remainingPercent: 62,
        resetsAtIso: nil
    )
    let win1w = QuotaWindow(
        id: "1w",
        label: "Weekly",
        kind: .weekly,
        remainingPercent: 80,
        resetsAtIso: nil
    )
    #expect(Presentation.shortWindowLabel(for: win5h) == "5h")
    #expect(Presentation.shortWindowLabel(for: win1w) == "1w")
    #expect(Presentation.orderedWindows(from: [win5h, win1w]).map(\.id) == ["1w", "5h"])
    #expect(Presentation.windowHealth(remainingPercent: 21, floorPercent: 0) == .healthy)
    #expect(Presentation.windowHealth(remainingPercent: 20, floorPercent: 0) == .approaching)
    #expect(Presentation.windowHealth(remainingPercent: 1, floorPercent: 0) == .approaching)
    #expect(Presentation.windowHealth(remainingPercent: 0, floorPercent: 0) == .breached)
    #expect(Presentation.windowHealth(remainingPercent: 40, floorPercent: 20) == .approaching)
    #expect(Presentation.windowHealth(remainingPercent: 20, floorPercent: 20) == .breached)
}
