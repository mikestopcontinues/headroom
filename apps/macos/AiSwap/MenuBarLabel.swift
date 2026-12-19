import AiSwapCore
import AppKit
import AppModels
import SwiftUI

private struct PinnedMeterItem {
    let icon: NSImage
    let percent: String
    let health: ReserveHealth
    let width: CGFloat
}

struct MenuBarLabel: View {
    let model: AppModel

    var body: some View {
        // Composite the status icon + health dot and all pinned provider icons + percentages
        // into a single Retina NSImage so NSStatusBarButton renders every pinned provider
        // cleanly with its native app icon instead of dropping nested SwiftUI views.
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
        let iconSize: CGFloat = 14
        let iconTextGap: CGFloat = 3
        let itemGap: CGFloat = 9
        let font = NSFont.monospacedDigitSystemFont(ofSize: 11.5, weight: .medium)

        let baseIconWidth: CGFloat = 18
        let leadingAfterBase: CGFloat = meters.isEmpty ? 0 : 7

        let prepared: [PinnedMeterItem] = meters.map { meter in
            let percentText = percentOnly(from: meter.text)
            let textWidth = ceil(
                (percentText as NSString).size(withAttributes: [.font: font]).width
            )
            return PinnedMeterItem(
                icon: ProviderIcon.nsImage(for: meter.provider),
                percent: percentText,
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
            // 1. Base AI Swap icon + worst-case health dot.
            let symbolConfig = NSImage.SymbolConfiguration(pointSize: 13, weight: .semibold)
            if let base = NSImage(
                systemSymbolName: "arrow.triangle.2.circlepath",
                accessibilityDescription: "AI Swap"
            )?.withSymbolConfiguration(symbolConfig) {
                let tinted = base.copy() as? NSImage ?? base
                tinted.isTemplate = false
                tinted.lockFocus()
                NSColor.labelColor.set()
                NSRect(origin: .zero, size: tinted.size).fill(using: .sourceAtop)
                tinted.unlockFocus()
                let symbolRect = NSRect(
                    x: 0,
                    y: (barHeight - tinted.size.height) / 2,
                    width: tinted.size.width,
                    height: tinted.size.height
                )
                tinted.draw(in: symbolRect)
            }

            if let dotColor {
                let dotRect = NSRect(x: baseIconWidth - 5.5, y: 2, width: 5, height: 5)
                dotColor.setFill()
                NSBezierPath(ovalIn: dotRect).fill()
            }

            // 2. Pinned provider icons + percentage labels.
            var cursorX = baseIconWidth + leadingAfterBase
            for item in prepared {
                let iconRect = NSRect(
                    x: cursorX,
                    y: (barHeight - iconSize) / 2,
                    width: iconSize,
                    height: iconSize
                )
                NSGraphicsContext.saveGraphicsState()
                let clipPath = NSBezierPath(
                    roundedRect: iconRect,
                    xRadius: 3.2,
                    yRadius: 3.2
                )
                clipPath.addClip()
                item.icon.draw(in: iconRect)
                NSGraphicsContext.restoreGraphicsState()

                let textColor: NSColor
                switch item.health {
                case .breached:
                    textColor = .systemRed
                case .approaching:
                    textColor = .systemOrange
                case .healthy, .unknown:
                    textColor = .labelColor
                }

                let attrs: [NSAttributedString.Key: Any] = [
                    .font: font,
                    .foregroundColor: textColor,
                ]
                let textSize = (item.percent as NSString).size(withAttributes: attrs)
                let textPoint = NSPoint(
                    x: cursorX + iconSize + iconTextGap,
                    y: (barHeight - textSize.height) / 2 + 0.5
                )
                (item.percent as NSString).draw(at: textPoint, withAttributes: attrs)

                cursorX += item.width + itemGap
            }

            return true
        }
        image.isTemplate = (meters.isEmpty && worstHealth == .unknown)
        return image
    }

    private func percentOnly(from meterText: String) -> String {
        if let spaceIdx = meterText.firstIndex(of: " ") {
            return String(meterText[meterText.index(after: spaceIdx)...])
        }
        return meterText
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
