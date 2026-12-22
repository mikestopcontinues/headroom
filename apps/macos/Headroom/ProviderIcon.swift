import AppKit
import HeadroomCore
import SwiftUI

/// Flat, backdrop-free vector brand marks for each supported AI service so the
/// menu bar, popover cards, and Settings share one crisp monochrome icon family.
enum ProviderIcon {
    static func drawMark(
        for provider: Provider,
        in rect: NSRect,
        color: NSColor
    ) {
        NSGraphicsContext.saveGraphicsState()
        color.setStroke()
        color.setFill()

        switch provider {
        case .claude:
            drawClaudeBurst(in: rect)
        case .codex:
            drawCodexKnot(in: rect)
        case .antigravity:
            drawAntigravityBell(in: rect)
        case .grokBuild:
            drawGrokSlash(in: rect)
        }

        NSGraphicsContext.restoreGraphicsState()
    }

    /// 4-point concave AI pinched star for the main menu bar icon.
    static func drawPinchedStar(in rect: NSRect, color: NSColor) {
        NSGraphicsContext.saveGraphicsState()
        color.setFill()

        let cx = rect.midX
        let cy = rect.midY
        let radius = min(rect.width, rect.height) * 0.48
        let pinch = radius * 0.14

        let top = NSPoint(x: cx, y: cy + radius)
        let right = NSPoint(x: cx + radius, y: cy)
        let bottom = NSPoint(x: cx, y: cy - radius)
        let left = NSPoint(x: cx - radius, y: cy)

        let star = NSBezierPath()
        star.move(to: top)
        star.curve(
            to: right,
            controlPoint1: NSPoint(x: cx + pinch, y: cy + pinch),
            controlPoint2: NSPoint(x: cx + pinch, y: cy + pinch)
        )
        star.curve(
            to: bottom,
            controlPoint1: NSPoint(x: cx + pinch, y: cy - pinch),
            controlPoint2: NSPoint(x: cx + pinch, y: cy - pinch)
        )
        star.curve(
            to: left,
            controlPoint1: NSPoint(x: cx - pinch, y: cy - pinch),
            controlPoint2: NSPoint(x: cx - pinch, y: cy - pinch)
        )
        star.curve(
            to: top,
            controlPoint1: NSPoint(x: cx - pinch, y: cy + pinch),
            controlPoint2: NSPoint(x: cx - pinch, y: cy + pinch)
        )
        star.close()
        star.fill()

        NSGraphicsContext.restoreGraphicsState()
    }

    /// Anthropic / Claude 8-ray radial starburst.
    private static func drawClaudeBurst(in rect: NSRect) {
        let cx = rect.midX
        let cy = rect.midY
        let outer = min(rect.width, rect.height) * 0.46
        let inner = outer * 0.20

        let path = NSBezierPath()
        path.lineCapStyle = .round
        path.lineWidth = max(1.3, min(rect.width, rect.height) * 0.115)

        let rayCount = 8
        for idx in 0..<rayCount {
            let angle = (CGFloat(idx) / CGFloat(rayCount)) * 2 * .pi + (.pi / 8)
            let radius = (idx % 2 == 0) ? outer : outer * 0.84
            path.move(
                to: NSPoint(
                    x: cx + cos(angle) * inner,
                    y: cy + sin(angle) * inner
                )
            )
            path.line(
                to: NSPoint(
                    x: cx + cos(angle) * radius,
                    y: cy + sin(angle) * radius
                )
            )
        }
        path.stroke()
    }

    /// OpenAI / Codex 6-loop geometric rosette knot.
    private static func drawCodexKnot(in rect: NSRect) {
        let cx = rect.midX
        let cy = rect.midY
        let size = min(rect.width, rect.height)
        let orbit = size * 0.20
        let loopRadius = size * 0.21

        let path = NSBezierPath()
        path.lineWidth = max(1.1, size * 0.085)
        path.lineJoinStyle = .round

        for idx in 0..<6 {
            let angle = (CGFloat(idx) / 6.0) * 2 * .pi
            let px = cx + cos(angle) * orbit
            let py = cy + sin(angle) * orbit
            let oval = NSRect(
                x: px - loopRadius,
                y: py - loopRadius,
                width: loopRadius * 2,
                height: loopRadius * 2
            )
            path.appendOval(in: oval)
        }
        path.stroke()
    }

    /// Google Antigravity filled organic bell curve (flat monochrome silhouette).
    private static func drawAntigravityBell(in rect: NSRect) {
        let side = min(rect.width, rect.height)
        let ox = rect.midX - side / 2
        let oy = rect.midY - side / 2
        let point: (CGFloat, CGFloat) -> NSPoint = { normX, normY in
            NSPoint(x: ox + normX * side, y: oy + normY * side)
        }

        let bell = NSBezierPath()
        bell.move(to: point(0.13, 0.15))
        // Left outer bell flank up to rounded dome apex.
        bell.curve(
            to: point(0.50, 0.89),
            controlPoint1: point(0.28, 0.30),
            controlPoint2: point(0.31, 0.89)
        )
        // Right outer bell flank down to right foot.
        bell.curve(
            to: point(0.87, 0.15),
            controlPoint1: point(0.69, 0.89),
            controlPoint2: point(0.72, 0.30)
        )
        // Rounded right foot tip into inner arch.
        bell.curve(
            to: point(0.77, 0.12),
            controlPoint1: point(0.90, 0.11),
            controlPoint2: point(0.83, 0.09)
        )
        // Inner arch rising to central vault.
        bell.curve(
            to: point(0.50, 0.48),
            controlPoint1: point(0.66, 0.22),
            controlPoint2: point(0.61, 0.48)
        )
        // Inner arch descending to left foot.
        bell.curve(
            to: point(0.23, 0.12),
            controlPoint1: point(0.39, 0.48),
            controlPoint2: point(0.34, 0.22)
        )
        // Rounded left foot tip back to start.
        bell.curve(
            to: point(0.13, 0.15),
            controlPoint1: point(0.17, 0.09),
            controlPoint2: point(0.10, 0.11)
        )
        bell.close()
        bell.fill()
    }

    /// xAI / Grok open ring sliced diagonally.
    private static func drawGrokSlash(in rect: NSRect) {
        let cx = rect.midX
        let cy = rect.midY
        let side = min(rect.width, rect.height)
        let radius = side * 0.35

        let ring = NSBezierPath()
        ring.lineCapStyle = .round
        ring.lineWidth = max(1.35, side * 0.12)
        // Open crescent leaving a clean break in the upper-right for the slash.
        ring.appendArc(
            withCenter: NSPoint(x: cx, y: cy),
            radius: radius,
            startAngle: 52,
            endAngle: 355,
            clockwise: false
        )
        ring.stroke()

        let slash = NSBezierPath()
        slash.lineCapStyle = .round
        slash.lineWidth = max(1.4, side * 0.125)
        slash.move(to: NSPoint(x: cx - side * 0.34, y: cy - side * 0.34))
        slash.line(to: NSPoint(x: cx + side * 0.40, y: cy + side * 0.40))
        slash.stroke()
    }

    static func templateImage(for provider: Provider, size: CGFloat) -> NSImage {
        let image = NSImage(
            size: NSSize(width: size, height: size),
            flipped: false
        ) { rect in
            drawMark(for: provider, in: rect.insetBy(dx: 0.5, dy: 0.5), color: .black)
            return true
        }
        image.isTemplate = true
        return image
    }

    static func pinchedStarImage(size: CGFloat) -> NSImage {
        let image = NSImage(
            size: NSSize(width: size, height: size),
            flipped: false
        ) { rect in
            drawPinchedStar(in: rect.insetBy(dx: 0.5, dy: 0.5), color: .black)
            return true
        }
        image.isTemplate = true
        return image
    }
}

struct ProviderIconView: View {
    let provider: Provider
    var size: CGFloat = 15

    var body: some View {
        Image(nsImage: ProviderIcon.templateImage(for: provider, size: size))
            .renderingMode(.template)
            .resizable()
            .interpolation(.high)
            .aspectRatio(contentMode: .fit)
            .frame(width: size, height: size)
            .foregroundStyle(.primary)
    }
}
