import SwiftUI

enum AetherPalette {
    static let background = Color(hex: 0x101219)
    static let surface = Color(hex: 0x181C27)
    static let surfaceHigh = Color(hex: 0x1E2332)
    static let surfaceElevated = Color(hex: 0x22283A)
    static let surfaceInset = Color(hex: 0x11141C)
    static let streamBackdrop = Color(hex: 0x050608)

    static let border = Color.white.opacity(0.08)
    static let borderStrong = Color.white.opacity(0.15)

    static let primary = Color(hex: 0xB7C4FF)
    static let onPrimary = Color(hex: 0x152560)
    static let secondaryContainer = Color(hex: 0x2E438B)
    static let onSecondaryContainer = Color(hex: 0xE4E9FF)

    static let textPrimary = Color(hex: 0xEEF1FA)
    static let textSecondary = Color(hex: 0x959DB3)
    static let textMuted = Color(hex: 0x7E859C)

    static let success = Color(hex: 0x7CE2BA)
    static let successBg = Color(hex: 0x7CE2BA).opacity(0.14)
    static let warning = Color(hex: 0xFBBF24)
    static let error = Color(hex: 0xFFB4BC)
    static let errorContainer = Color(hex: 0x3A2025)

    static let smoothSpring = Animation.spring(response: 0.34, dampingFraction: 0.82)
}

extension Color {
    init(hex: UInt32, alpha: Double = 1.0) {
        let r = Double((hex >> 16) & 0xFF) / 255.0
        let g = Double((hex >> 8) & 0xFF) / 255.0
        let b = Double(hex & 0xFF) / 255.0
        self.init(.sRGB, red: r, green: g, blue: b, opacity: alpha)
    }
}

struct AetherBrandMark: View {
    var size: CGFloat = 32

    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: size * 0.28, style: .continuous)
                .fill(
                    LinearGradient(
                        colors: [Color(hex: 0x2C3E8F), Color(hex: 0x171F45)],
                        startPoint: .topLeading,
                        endPoint: .bottomTrailing
                    )
                )
                .overlay(
                    RoundedRectangle(cornerRadius: size * 0.28, style: .continuous)
                        .stroke(AetherPalette.primary.opacity(0.42), lineWidth: 1)
                )

            Path { path in
                let w = size
                let h = size
                path.move(to: CGPoint(x: w * 0.50, y: h * 0.19))
                path.addLine(to: CGPoint(x: w * 0.77, y: h * 0.78))
                path.addLine(to: CGPoint(x: w * 0.64, y: h * 0.78))
                path.addLine(to: CGPoint(x: w * 0.50, y: h * 0.46))
                path.addLine(to: CGPoint(x: w * 0.36, y: h * 0.78))
                path.addLine(to: CGPoint(x: w * 0.23, y: h * 0.78))
                path.closeSubpath()
            }
            .fill(AetherPalette.primary)

            Capsule()
                .fill(AetherPalette.success)
                .frame(width: size * 0.22, height: size * 0.09)
                .offset(y: size * 0.18)
        }
        .frame(width: size, height: size)
    }
}

struct AetherCard<Content: View>: View {
    let content: Content
    init(@ViewBuilder content: () -> Content) { self.content = content() }

    var body: some View {
        content
            .padding(16)
            .background(
                RoundedRectangle(cornerRadius: 20, style: .continuous)
                    .fill(AetherPalette.surface)
                    .overlay(
                        RoundedRectangle(cornerRadius: 20, style: .continuous)
                            .stroke(AetherPalette.border, lineWidth: 1)
                    )
            )
    }
}
