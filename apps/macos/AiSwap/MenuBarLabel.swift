import AiSwapCore
import AppModels
import SwiftUI

struct MenuBarLabel: View {
    let model: AppModel

    var body: some View {
        HStack(spacing: 5) {
            ZStack(alignment: .bottomTrailing) {
                Image(systemName: "arrow.triangle.2.circlepath")
                    .font(.system(size: 13, weight: .semibold))
                Circle()
                    .fill(healthColor(model.snapshot.worstHealth))
                    .frame(width: 6, height: 6)
                    .offset(x: 2, y: 1)
            }

            if !model.pinnedMenuBarMeters.isEmpty {
                HStack(spacing: 6) {
                    ForEach(model.pinnedMenuBarMeters, id: \.provider) { meter in
                        Text(meter.text)
                            .font(.system(size: 11, weight: .medium).monospacedDigit())
                            .foregroundStyle(pinnedColor(meter.health))
                    }
                }
            }
        }
        .accessibilityLabel("AI Swap")
    }

    private func healthColor(_ health: ReserveHealth) -> Color {
        switch health {
        case .healthy:
            return .green
        case .approaching:
            return .orange
        case .breached:
            return .red
        case .unknown:
            return .secondary
        }
    }

    private func pinnedColor(_ health: ReserveHealth) -> Color {
        switch health {
        case .breached:
            return .red
        case .approaching:
            return .orange
        case .healthy, .unknown:
            return .primary
        }
    }
}
