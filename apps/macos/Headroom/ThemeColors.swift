import AppKit
import HeadroomCore
import SwiftUI

/// Keeps `.green`, `.yellow`, and `.red` on native SwiftUI vibrant system colors, and lifts
/// Apple's Dark Mode `NSColor.systemOrange` slightly toward white (preserving its exact hue angle)
/// so it harmonizes with vibrant Dark Mode glass without `plusLighter` shifting `.orange` to yellow.
enum ThemeColors {
    static func nonVibrantOrange(
        colorScheme: ColorScheme,
        contrast: ColorSchemeContrast
    ) -> Color {
        guard colorScheme == .dark else {
            return .orange
        }

        let appearanceName: NSAppearance.Name =
            contrast == .increased ? .accessibilityHighContrastDarkAqua : .darkAqua

        var resolved: NSColor?
        if let appearance = NSAppearance(named: appearanceName) {
            appearance.performAsCurrentDrawingAppearance {
                resolved = NSColor.systemOrange.usingColorSpace(.sRGB)
            }
        } else {
            resolved = NSColor.systemOrange.usingColorSpace(.sRGB)
        }

        guard let base = resolved else {
            return .orange
        }

        let lifted = base.blended(withFraction: 0.24, of: .white) ?? base
        return Color(
            red: Double(lifted.redComponent),
            green: Double(lifted.greenComponent),
            blue: Double(lifted.blueComponent),
            opacity: Double(lifted.alphaComponent)
        )
    }

    static func meterColor(
        for level: UsageLevel,
        colorScheme: ColorScheme,
        contrast: ColorSchemeContrast
    ) -> Color {
        switch level {
        case .healthy:
            return .green
        case .caution:
            return .yellow
        case .low:
            return nonVibrantOrange(colorScheme: colorScheme, contrast: contrast)
        case .out:
            return .red
        case .unknown:
            return .secondary
        }
    }
}
