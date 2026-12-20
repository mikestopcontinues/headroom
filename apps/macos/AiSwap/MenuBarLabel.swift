import AiSwapCore
import AiSwapKit
import AppKit
import AppModels
import SwiftUI

struct MenuBarLabel: View {
    let model: AppModel

    var body: some View {
        // When no providers are pinned, show the AI pinched star + health dot.
        // When providers are pinned, show only the pinned flat service marks +
        // dual thin vertical bars (1w left, 5h right) always colored green/amber/red.
        Image(
            nsImage: renderMenuBarStrip(
                worstHealth: model.snapshot.worstHealth,
                meters: model.pinnedBarMeters
            )
        )
        .accessibilityLabel("AI Swap")
    }

    private func renderMenuBarStrip(
        worstHealth: ReserveHealth,
        meters: [PinnedBarMeter]
    ) -> NSImage {
        let barHeight: CGFloat = 22

        if meters.isEmpty {
            return renderStarOnly(worstHealth: worstHealth, barHeight: barHeight)
        }

        let iconSize: CGFloat = 16.5
        let iconBarGap: CGFloat = 3
        let itemGap: CGFloat = 9
        let dualBarWidth: CGFloat = 3
        let dualBarGap: CGFloat = 1.5
        let singleBarWidth: CGFloat = 4
        let meterHeight: CGFloat = 16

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
            var cursorX: CGFloat = 0
            let barY = (barHeight - meterHeight) / 2

            for (idx, meter) in meters.enumerated() {
                let iconRect = NSRect(
                    x: cursorX,
                    y: (barHeight - iconSize) / 2,
                    width: iconSize,
                    height: iconSize
                )
                ProviderIcon.drawMark(for: meter.provider, in: iconRect, color: .labelColor)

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
                        floorPercent: meter.reserveFloorPercent
                    )
                    drawVerticalBar(
                        in: NSRect(
                            x: barStartX + dualBarWidth + dualBarGap,
                            y: barY,
                            width: dualBarWidth,
                            height: meterHeight
                        ),
                        remainingPercent: fiveHour,
                        floorPercent: meter.reserveFloorPercent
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
                        floorPercent: meter.reserveFloorPercent
                    )
                }

                cursorX += widths[idx] + itemGap
            }

            return true
        }
        image.isTemplate = false
        return image
    }

    private func renderStarOnly(worstHealth: ReserveHealth, barHeight: CGFloat) -> NSImage {
        let width: CGFloat = 21
        let dotColor = healthNSColor(worstHealth)
        let image = NSImage(size: NSSize(width: width, height: barHeight), flipped: false) { _ in
            let starRect = NSRect(x: 0.5, y: (barHeight - 17) / 2, width: 17, height: 17)
            ProviderIcon.drawPinchedStar(in: starRect, color: .labelColor)
            if let dotColor {
                let dotRect = NSRect(x: width - 6, y: 2.5, width: 5.5, height: 5.5)
                dotColor.setFill()
                NSBezierPath(ovalIn: dotRect).fill()
            }
            return true
        }
        image.isTemplate = (worstHealth == .unknown)
        return image
    }

    private func drawVerticalBar(
        in rect: NSRect,
        remainingPercent: Double?,
        floorPercent: UInt8
    ) {
        let radius = rect.width / 2
        let track = NSBezierPath(roundedRect: rect, xRadius: radius, yRadius: radius)

        let health: ReserveHealth =
            remainingPercent.map {
                Presentation.windowHealth(
                    remainingPercent: max(0, min(100, $0)),
                    floorPercent: floorPercent
                )
            } ?? .unknown

        if health == .breached {
            // Keep breached / 0% bars unmistakably red even when fill height is 0.
            NSColor.systemRed.withAlphaComponent(0.38).setFill()
            track.fill()
            NSColor.systemRed.withAlphaComponent(0.95).setStroke()
            track.lineWidth = 0.75
            track.stroke()
        } else {
            NSColor.labelColor.withAlphaComponent(0.22).setFill()
            track.fill()
        }

        if let remainingPercent {
            let clamped = max(0, min(100, remainingPercent))
            let fillHeight = rect.height * CGFloat(clamped / 100.0)
            let visibleFill = (health == .breached) ? max(2.0, fillHeight) : fillHeight
            if visibleFill > 0.5 {
                let fillRect = NSRect(
                    x: rect.minX,
                    y: rect.minY,
                    width: rect.width,
                    height: min(rect.height, visibleFill)
                )
                let fillPath = NSBezierPath(
                    roundedRect: fillRect,
                    xRadius: radius,
                    yRadius: radius
                )
                meterBarColor(for: health).setFill()
                fillPath.fill()
            }
        }

        if floorPercent > 0 {
            let tickY = rect.minY + rect.height * CGFloat(Double(floorPercent) / 100.0)
            let tickRect = NSRect(
                x: rect.minX - 0.5,
                y: tickY - 0.5,
                width: rect.width + 1.0,
                height: 1.0
            )
            NSColor.labelColor.withAlphaComponent(0.75).setFill()
            tickRect.fill()
        }
    }

    private func meterBarColor(for health: ReserveHealth) -> NSColor {
        switch health {
        case .healthy:
            return .systemGreen
        case .approaching:
            return .systemOrange
        case .breached:
            return .systemRed
        case .unknown:
            return .secondaryLabelColor
        }
    }

    private func healthNSColor(_ health: ReserveHealth) -> NSColor? {
        switch health {
        case .healthy:
            return .systemGreen
        case .approaching:
            return .systemOrange
        case .breached:
            return .systemRed
        case .unknown:
            return nil
        }
    }
}
