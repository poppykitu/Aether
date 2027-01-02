import SwiftUI

struct StreamHudOverlay: View {
    let metrics: StreamMetrics
    let config: StreamConfig
    @State private var collapsed = false

    var body: some View {
        Button {
            withAnimation(AetherPalette.smoothSpring) { collapsed.toggle() }
        } label: {
            HStack(spacing: 10) {
                Circle()
                    .fill(statusColor)
                    .frame(width: 7, height: 7)

                if config.hudShowFps {
                    metricItem("\(metrics.fps)", unit: "FPS", color: AetherPalette.textPrimary)
                }

                if !collapsed {
                    if config.hudShowNetMs, metrics.rttMs >= 0 {
                        metricItem(String(format: "%.1f", metrics.rttMs), unit: "ms", color: latencyColor(metrics.rttMs))
                    }
                    if config.hudShowVideoMs, metrics.videoMs >= 0 {
                        metricItem(String(format: "%.1f", metrics.videoMs), unit: "vid", color: AetherPalette.textSecondary)
                    }
                    if config.hudShowLoss {
                        metricItem(String(format: "%.1f%%", metrics.lossPct), unit: "loss", color: metrics.lossPct > 1.5 ? AetherPalette.error : AetherPalette.textSecondary)
                    }
                    if config.hudShowBitrate {
                        metricItem(String(format: "%.1f", Double(metrics.bitrateKbps) / 1000.0), unit: "Mbps", color: AetherPalette.primary)
                    }
                    if config.hudShowCodec {
                        Text(metrics.codecLabel)
                            .font(.system(size: 10, weight: .bold, design: .monospaced))
                            .foregroundColor(AetherPalette.primary)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(Capsule().fill(AetherPalette.primary.opacity(0.16)))
                    }
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .background(
                Capsule()
                    .fill(Color.black.opacity(0.62))
                    .overlay(Capsule().stroke(Color.white.opacity(0.14), lineWidth: 1))
            )
        }
        .buttonStyle(.plain)
    }

    private func metricItem(_ value: String, unit: String, color: Color) -> some View {
        HStack(spacing: 2) {
            Text(value)
                .font(.system(size: 11, weight: .bold, design: .monospaced))
                .foregroundColor(color)
            Text(unit)
                .font(.system(size: 9, weight: .medium))
                .foregroundColor(AetherPalette.textMuted)
        }
    }

    private var statusColor: Color {
        if metrics.lossPct > 3.0 || metrics.rttMs > 80 { return AetherPalette.error }
        if metrics.lossPct > 1.0 || metrics.rttMs > 40 { return AetherPalette.warning }
        return AetherPalette.success
    }

    private func latencyColor(_ ms: Float) -> Color {
        if ms > 60 { return AetherPalette.error }
        if ms > 30 { return AetherPalette.warning }
        return AetherPalette.success
    }
}
