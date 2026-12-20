import AiSwapCore
import AppKit
import AppModels
import SwiftUI

private struct PinnedMeterItem {
    let provider: Provider
    let valueText: String
    let health: ReserveHealth
    let width: CGFloat
}

struct MenuBarLabel: View {
    let model: AppModel

    var body: some View {
        // Composite the status icon + health dot and all pinned flat provider marks +
        // numeric headroom (without `%` to keep the menu bar tight) into a single Retina NSImage.
        Image(
            nsImage: renderMenuBarStrip(
                worstHealth: model.snapshot.worstHealth,
                meters: model.pinnedMenuBarMeters
            )
        )
        .accessibilityLabel("AI Swap")
    }

    private func renderMenuBarStrip(
        worstHealth: ReserveHealth,
        meters: [(provider: Provider, text: String, health: ReserveHealth)]
    ) -> NSImage {
        let barHeight: CGFloat = 18
        let iconSize: CGFloat = 13
        let iconTextGap: CGFloat = 3
        let itemGap: CGFloat = 8
        let font = NSFont.monospacedDigitSystemFont(ofSize: 11.5, weight: .medium)

        let baseIconWidth: CGFloat = 18
        let leadingAfterBase: CGFloat = meters.isEmpty ? 0 : 7

        let prepared: [PinnedMeterItem] = meters.map { meter in
            let compactValue = numericOnly(from: meter.text)
            let textWidth = ceil(
                (compactValue as NSString).size(withAttributes: [.font: font]).width
            )
            return PinnedMeterItem(
                provider: meter.provider,
                valueText: compactValue,
                health: meter.health,
                width: iconSize + iconTextGap + textWidth
            )
        }

        let metersWidth = prepared.enumerated().reduce(CGFloat(0)) { acc, pair in
            acc + pair.element.width + (pair.offset > 0 ? itemGap : 0)
        }
        let totalWidth = baseIconWidth + leadingAfterBase + metersWidth
        let dotColor = healthNSColor(worstHealth)

        let image = NSImage(
            size: NSSize(width: totalWidth, height: barHeight),
            flipped: false
        ) { _ in
            // 1. Base AI pinched star icon + worst-case health dot.
            let starRect = NSRect(
                x: 0.5,
                y: (barHeight - 14) / 2,
                width: 14,
                height: 14
            )
            ProviderIcon.drawPinchedStar(in: starRect, color: .labelColor)

            if let dotColor {
                let dotRect = NSRect(x: baseIconWidth - 5.5, y: 2, width: 5, height: 5)
                dotColor.setFill()
                NSBezierPath(ovalIn: dotRect).fill()
            }

            // 2. Flat backdrop-free provider marks + compact numeric headroom (no `%`).
            var cursorX = baseIconWidth + leadingAfterBase
            for item in prepared {
                let tint: NSColor
                switch item.health {
                case .breached:
                    tint = .systemRed
                case .approaching:
                    tint = .systemOrange
                case .healthy, .unknown:
                    tint = .labelColor
                }

                let iconRect = NSRect(
                    x: cursorX,
                    y: (barHeight - iconSize) / 2,
                    width: iconSize,
                    height: iconSize
                )
                ProviderIcon.drawMark(for: item.provider, in: iconRect, color: tint)

                let attrs: [NSAttributedString.Key: Any] = [
                    .font: font,
                    .foregroundColor: tint,
                ]
                let textSize = (item.valueText as NSString).size(withAttributes: attrs)
                let textPoint = NSPoint(
                    x: cursorX + iconSize + iconTextGap,
                    y: (barHeight - textSize.height) / 2 + 0.5
                )
                (item.valueText as NSString).draw(at: textPoint, withAttributes: attrs)

                cursorX += item.width + itemGap
            }

            return true
        }
        image.isTemplate = (meters.isEmpty && worstHealth == .unknown)
        return image
    }

    private func numericOnly(from meterText: String) -> String {
        let valuePart: String
        if let spaceIdx = meterText.firstIndex(of: " ") {
            valuePart = String(meterText[meterText.index(after: spaceIdx)...])
        } else {
            valuePart = meterText
        }
        return valuePart.replacingOccurrences(of: "%", with: "")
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
