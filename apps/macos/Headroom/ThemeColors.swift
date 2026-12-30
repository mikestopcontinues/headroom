import AppKit
import HeadroomCore
import SwiftUI

/// Resolves Apple system semantic colors into concrete sRGB `Color` values for the active
/// appearance so macOS `MenuBarExtra(.window)` vibrancy (`plusLighter` / `plusDarker`) never
/// hue-shifts `.orange` into yellow or washes out `.green` / `.red` status meters.
enum ThemeColors {
    static func systemColor(
        _ nsColor: NSColor,
        colorScheme: ColorScheme,
        contrast: ColorSchemeContrast
    ) -> Color {
        let appearanceName: NSAppearance.Name
        switch (colorScheme, contrast) {
        case (.dark, .increased):
            appearanceName = .accessibilityHighContrastDarkAqua
        case (.dark, _):
            appearanceName = .darkAqua
        case (_, .increased):
            appearanceName = .accessibilityHighContrastAqua
        default:
            appearanceName = .aqua
        }

        var resolved: NSColor?
        if let appearance = NSAppearance(named: appearanceName) {
            appearance.performAsCurrentDrawingAppearance {
                resolved = nsColor.usingColorSpace(.sRGB)
            }
        } else {
            resolved = nsColor.usingColorSpace(.sRGB)
        }

        guard let resolved else {
            return Color(nsColor: nsColor)
        }

        return Color(
            red: Double(resolved.redComponent),
            green: Double(resolved.greenComponent),
            blue: Double(resolved.blueComponent),
            opacity: Double(resolved.alphaComponent)
        )
    }

    static func meterColor(
        for level: UsageLevel,
        colorScheme: ColorScheme,
        contrast: ColorSchemeContrast
    ) -> Color {
        switch level {
        case .healthy:
            return systemColor(.systemGreen, colorScheme: colorScheme, contrast: contrast)
        case .caution:
            return systemColor(.systemYellow, colorScheme: colorScheme, contrast: contrast)
        case .low:
            return systemColor(.systemOrange, colorScheme: colorScheme, contrast: contrast)
        case .out:
            return systemColor(.systemRed, colorScheme: colorScheme, contrast: contrast)
        case .unknown:
            return .secondary
        }
    }
}
