import AppKit
import AppModels
import HeadroomCore
import HeadroomKit
import SwiftUI

struct MenuBarLabel: View {
    let model: AppModel

    private var iconColor: NSColor {
        model.isDevBuild
            ? NSColor.labelColor.withAlphaComponent(0.45)
            : .labelColor
    }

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
        .accessibilityLabel(model.isDevBuild ? "Headroom Dev" : "Headroom")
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
                ProviderIcon.drawMark(for: meter.provider, in: iconRect, color: iconColor)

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
            ProviderIcon.drawPinchedStar(in: starRect, color: iconColor)
            if let dotColor {
                let dotRect = NSRect(x: width - 6, y: 2.5, width: 5.5, height: 5.5)
                dotColor.setFill()
                NSBezierPath(ovalIn: dotRect).fill()
            }
            return true
        }
        image.isTemplate = (!model.isDevBuild && worstHealth == .unknown)
        return image
    }

    private func drawVerticalBar(
        in rect: NSRect,
        remainingPercent: Double?,
        floorPercent: UInt8
    ) {
        let radius = rect.width / 2
        let track = NSBezierPath(roundedRect: rect, xRadius: radius, yRadius: radius)
        NSColor.labelColor.withAlphaComponent(0.22).setFill()
        track.fill()

        if let remainingPercent {
            let clamped = max(0, min(100, remainingPercent))
            let health = Presentation.windowHealth(
                remainingPercent: clamped,
                floorPercent: floorPercent
            )
            let fillHeight = rect.height * CGFloat(clamped / 100.0)
            let visibleFill = (health == .breached) ? max(2.5, fillHeight) : fillHeight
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
