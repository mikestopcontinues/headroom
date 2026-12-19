import AiSwapCore
import AppKit
import SwiftUI

@MainActor
enum ProviderIcon {
    private static var cache: [Provider: NSImage] = [:]

    static func bundleID(for provider: Provider) -> String {
        switch provider {
        case .claude:
            return "com.anthropic.claudefordesktop"
        case .codex:
            return "com.openai.codex"
        case .antigravity:
            return "com.google.antigravity"
        case .grokBuild:
            return "com.todesktop.230313mzl4w4u92"
        }
    }

    static func fallbackAppPath(for provider: Provider) -> String {
        switch provider {
        case .claude:
            return "/Applications/Claude.app"
        case .codex:
            return "/Applications/ChatGPT.app"
        case .antigravity:
            return "/Applications/Antigravity.app"
        case .grokBuild:
            return "/Applications/Grok Build.app"
        }
    }

    static func fallbackSymbolName(for provider: Provider) -> String {
        switch provider {
        case .claude:
            return "sparkles"
        case .codex:
            return "cpu"
        case .antigravity:
            return "paperplane.fill"
        case .grokBuild:
            return "hammer.fill"
        }
    }

    static func nsImage(for provider: Provider) -> NSImage {
        if let cached = cache[provider] {
            return cached
        }
        let workspace = NSWorkspace.shared
        let appURL = workspace.urlForApplication(withBundleIdentifier: bundleID(for: provider))
        let resolvedPath = appURL?.path ?? fallbackAppPath(for: provider)

        let image: NSImage
        if FileManager.default.fileExists(atPath: resolvedPath) {
            image = workspace.icon(forFile: resolvedPath)
        } else if let symbol = NSImage(
            systemSymbolName: fallbackSymbolName(for: provider),
            accessibilityDescription: nil
        ) {
            image = symbol
        } else {
            image = NSImage(size: NSSize(width: 16, height: 16))
        }
        cache[provider] = image
        return image
    }
}

struct ProviderIconView: View {
    let provider: Provider
    var size: CGFloat = 16

    var body: some View {
        Image(nsImage: ProviderIcon.nsImage(for: provider))
            .resizable()
            .interpolation(.high)
            .aspectRatio(contentMode: .fit)
            .frame(width: size, height: size)
            .clipShape(RoundedRectangle(cornerRadius: size * 0.22, style: .continuous))
    }
}
