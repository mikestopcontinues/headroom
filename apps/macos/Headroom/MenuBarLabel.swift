import AppKit
import AppModels
import HeadroomCore
import HeadroomKit
import SwiftUI

struct MenuBarLabel: View {
    let model: AppModel

    var body: some View {
        // When no providers are pinned, show the AI pinched star + status dot.
        // When providers are pinned, show only the pinned flat service marks +
        // dual thin vertical bars (1w left, 5h right) colored via Apple system colors.
        Image(
            nsImage: renderMenuBarStrip(
                worstLevel: model.snapshot.worstLevel,
                meters: model.pinnedBarMeters
            )
        )
        .accessibilityLabel(model.isDevBuild ? "Headroom Dev" : "Headroom")
    }

    private func renderMenuBarStrip(
        worstLevel: UsageLevel,
        meters: [PinnedBarMeter]
    ) -> NSImage {
        let barHeight: CGFloat = 22

        if meters.isEmpty {
            return renderStarOnly(worstLevel: worstLevel, barHeight: barHeight)
        }

        let iconSize: CGFloat = 16.5
        let iconBarGap: CGFloat = 3
        let itemGap: CGFloat = 9
        let dualBarWidth: CGFloat = 3
        let dualBarGap: CGFloat = 1.5
        let singleBarWidth: CGFloat = 4
        let meterHeight: CGFloat = 16
        let isDev = model.isDevBuild

        let widths: [CGFloat] = meters.map { meter in
            let hasDual = meter.weeklyRemaining != nil && meter.fiveHourRemaining != nil
            let barsWidth = hasDual ? (dualBarWidth * 2 + dualBarGap) : singleBarWidth
            return iconSize + iconBarGap + barsWidth
        }

        let totalWidth = widths.enumerated().reduce(CGFloat(0)) { acc, pair in
            acc + pair.element + (pair.offset > 0 ? itemGap : 0)
        }

        let image = NSImage(
            size: NSSize(width: totalWidth, height: barHeight),
            flipped: false
        ) { _ in
            let markColor: NSColor =
                isDev ? NSColor.labelColor.withAlphaComponent(0.45) : .labelColor
            var cursorX: CGFloat = 0
            let barY = (barHeight - meterHeight) / 2

            for (idx, meter) in meters.enumerated() {
                let iconRect = NSRect(
                    x: cursorX,
                    y: (barHeight - iconSize) / 2,
                    width: iconSize,
                    height: iconSize
                )
                ProviderIcon.drawMark(for: meter.provider, in: iconRect, color: markColor)

                let barStartX = cursorX + iconSize + iconBarGap
                if let weekly = meter.weeklyRemaining, let fiveHour = meter.fiveHourRemaining {
                    // Dual micro-bars: 1w on left, 5h on right.
                    drawVerticalBar(
                        in: NSRect(
                            x: barStartX,
                            y: barY,
                            width: dualBarWidth,
                            height: meterHeight
                        ),
                        remainingPercent: weekly,
                        cautionThreshold: meter.cautionThresholdPercent,
                        lowThreshold: meter.lowThresholdPercent
                    )
                    drawVerticalBar(
                        in: NSRect(
                            x: barStartX + dualBarWidth + dualBarGap,
                            y: barY,
                            width: dualBarWidth,
                            height: meterHeight
                        ),
                        remainingPercent: fiveHour,
                        cautionThreshold: meter.cautionThresholdPercent,
                        lowThreshold: meter.lowThresholdPercent
                    )
                } else {
                    let singleRem = meter.weeklyRemaining ?? meter.fiveHourRemaining
                    drawVerticalBar(
                        in: NSRect(
                            x: barStartX,
                            y: barY,
                            width: singleBarWidth,
                            height: meterHeight
                        ),
                        remainingPercent: singleRem,
                        cautionThreshold: meter.cautionThresholdPercent,
                        lowThreshold: meter.lowThresholdPercent
                    )
                }

                cursorX += widths[idx] + itemGap
            }

            return true
        }
        image.isTemplate = false
        return image
    }

    private func renderStarOnly(worstLevel: UsageLevel, barHeight: CGFloat) -> NSImage {
        let width: CGFloat = 21
        let isDev = model.isDevBuild
        let image = NSImage(size: NSSize(width: width, height: barHeight), flipped: false) { _ in
            let markColor: NSColor =
                isDev ? NSColor.labelColor.withAlphaComponent(0.45) : .labelColor
            let starRect = NSRect(x: 0.5, y: (barHeight - 17) / 2, width: 17, height: 17)
            ProviderIcon.drawPinchedStar(in: starRect, color: markColor)
            if let dotColor = levelNSColor(worstLevel) {
                let dotRect = NSRect(x: width - 6, y: 2.5, width: 5.5, height: 5.5)
                dotColor.setFill()
                NSBezierPath(ovalIn: dotRect).fill()
            }
            return true
        }
        image.isTemplate = (!isDev && worstLevel == .unknown)
        return image
    }

    private func drawVerticalBar(
        in rect: NSRect,
        remainingPercent: Double?,
        cautionThreshold: UInt8,
        lowThreshold: UInt8
    ) {
        let radius = rect.width / 2
        let track = NSBezierPath(roundedRect: rect, xRadius: radius, yRadius: radius)
        NSColor.labelColor.withAlphaComponent(0.22).setFill()
        track.fill()

        if let remainingPercent {
            let clamped = max(0, min(100, remainingPercent))
            let level = Presentation.windowLevel(
                remainingPercent: clamped,
                cautionThreshold: cautionThreshold,
                lowThreshold: lowThreshold
            )
            let visibleFill = CGFloat(
                Presentation.visibleBarLength(
                    remainingPercent: clamped,
                    totalLength: Double(rect.height),
                    minimumBump: Double(rect.width)
                )
            )
            if visibleFill > 0 {
                let fillRect = NSRect(
                    x: rect.minX,
                    y: rect.minY,
                    width: rect.width,
                    height: visibleFill
                )
                let fillPath = NSBezierPath(
                    roundedRect: fillRect,
                    xRadius: radius,
                    yRadius: radius
                )
                meterBarColor(for: level).setFill()
                fillPath.fill()
            }
        }
    }

    private func meterBarColor(for level: UsageLevel) -> NSColor {
        switch level {
        case .healthy:
            return .systemGreen
        case .caution:
            return .systemYellow
        case .low:
            return .systemOrange
        case .out:
            return .systemRed
        case .unknown:
            return .secondaryLabelColor
        }
    }

    private func levelNSColor(_ level: UsageLevel) -> NSColor? {
        switch level {
        case .healthy:
            return .systemGreen
        case .caution:
            return .systemYellow
        case .low:
            return .systemOrange
        case .out:
            return .systemRed
        case .unknown:
            return nil
        }
    }
}
