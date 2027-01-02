import SwiftUI
import UIKit

final class VirtualGamepadState: ObservableObject {
    var buttons: Int32 = 0
    var lt: Int32 = 0
    var rt: Int32 = 0
    var lx: Int32 = 0
    var ly: Int32 = 0
    var rx: Int32 = 0
    var ry: Int32 = 0

    func setButton(_ mask: Int32, pressed: Bool) {
        if pressed { buttons |= mask } else { buttons &= ~mask }
        emit()
    }

    func setTrigger(left: Bool, pressed: Bool) {
        if left { lt = pressed ? 255 : 0 } else { rt = pressed ? 255 : 0 }
        emit()
    }

    func setStick(left: Bool, x: CGFloat, y: CGFloat) {
        let ix = Int32((min(max(x, -1), 1) * 32767).rounded())
        let iy = Int32((min(max(-y, -1), 1) * 32767).rounded())
        if left { lx = ix; ly = iy } else { rx = ix; ry = iy }
        emit()
    }

    private func emit() {
        aether_ios_send_gamepad(buttons, lt, rt, lx, ly, rx, ry)
    }
}

struct VirtualGamepadOverlay: View {
    @StateObject private var state = VirtualGamepadState()

    var body: some View {
        VStack {
            HStack {
                HStack(spacing: 8) {
                    PadTriggerButton(label: "LT") { state.setTrigger(left: true, pressed: $0) }
                    PadTriggerButton(label: "LB") { state.setButton(0x0100, pressed: $0) }
                }
                Spacer()
                HStack(spacing: 8) {
                    PadTriggerButton(label: "RB") { state.setButton(0x0200, pressed: $0) }
                    PadTriggerButton(label: "RT") { state.setTrigger(left: false, pressed: $0) }
                }
            }
            .padding(.horizontal, 26)
            .padding(.top, 52)

            Spacer()

            HStack(alignment: .bottom) {
                VStack(spacing: 12) {
                    DpadCluster { mask, down in state.setButton(mask, pressed: down) }
                    VirtualThumbstick(label: "L") { x, y in state.setStick(left: true, x: x, y: y) }
                }
                Spacer()
                HStack(spacing: 12) {
                    PadSmallButton(icon: "square.on.square") { state.setButton(0x0020, pressed: $0) }
                    PadSmallButton(icon: "line.3.horizontal") { state.setButton(0x0010, pressed: $0) }
                }
                .padding(.bottom, 16)
                Spacer()
                VStack(spacing: 12) {
                    AbxyCluster { mask, down in state.setButton(mask, pressed: down) }
                    VirtualThumbstick(label: "R") { x, y in state.setStick(left: false, x: x, y: y) }
                }
            }
            .padding(.horizontal, 28)
            .padding(.bottom, 16)
        }
    }
}

private struct PadTriggerButton: View {
    let label: String
    let onChange: (Bool) -> Void
    @State private var pressed = false

    var body: some View {
        Text(label)
            .font(.system(size: 12, weight: .bold, design: .rounded))
            .foregroundColor(pressed ? AetherPalette.onPrimary : .white.opacity(0.9))
            .frame(width: 56, height: 32)
            .background(
                Capsule()
                    .fill(pressed ? AetherPalette.primary : Color.black.opacity(0.45))
                    .overlay(Capsule().stroke(Color.white.opacity(0.24), lineWidth: 1))
            )
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { _ in
                        if !pressed {
                            pressed = true
                            UIImpactFeedbackGenerator(style: .light).impactOccurred()
                            onChange(true)
                        }
                    }
                    .onEnded { _ in
                        pressed = false
                        onChange(false)
                    }
            )
    }
}

private struct PadSmallButton: View {
    let icon: String
    let onChange: (Bool) -> Void
    @State private var pressed = false

    var body: some View {
        Image(systemName: icon)
            .font(.system(size: 11, weight: .semibold))
            .foregroundColor(.white.opacity(0.85))
            .frame(width: 34, height: 28)
            .background(
                Capsule()
                    .fill(pressed ? AetherPalette.primary.opacity(0.75) : Color.black.opacity(0.4))
                    .overlay(Capsule().stroke(Color.white.opacity(0.2), lineWidth: 1))
            )
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { _ in
                        if !pressed { pressed = true; onChange(true) }
                    }
                    .onEnded { _ in pressed = false; onChange(false) }
            )
    }
}

private struct PadFaceButton: View {
    let title: String
    let accent: Color
    let onChange: (Bool) -> Void
    @State private var pressed = false

    var body: some View {
        Text(title)
            .font(.system(size: 15, weight: .bold, design: .rounded))
            .foregroundColor(pressed ? .black : accent)
            .frame(width: 44, height: 44)
            .background(
                Circle()
                    .fill(pressed ? accent : Color.black.opacity(0.48))
                    .overlay(Circle().stroke(accent.opacity(0.55), lineWidth: 1.2))
            )
            .scaleEffect(pressed ? 0.92 : 1.0)
            .animation(.easeOut(duration: 0.08), value: pressed)
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { _ in
                        if !pressed {
                            pressed = true
                            UIImpactFeedbackGenerator(style: .light).impactOccurred()
                            onChange(true)
                        }
                    }
                    .onEnded { _ in pressed = false; onChange(false) }
            )
    }
}

private struct AbxyCluster: View {
    let onButton: (Int32, Bool) -> Void

    var body: some View {
        VStack(spacing: 4) {
            PadFaceButton(title: "Y", accent: Color(hex: 0xFBBF24)) { onButton(0x8000, $0) }
            HStack(spacing: 34) {
                PadFaceButton(title: "X", accent: Color(hex: 0x60A5FA)) { onButton(0x4000, $0) }
                PadFaceButton(title: "B", accent: Color(hex: 0xF87171)) { onButton(0x2000, $0) }
            }
            PadFaceButton(title: "A", accent: Color(hex: 0x4ADE80)) { onButton(0x1000, $0) }
        }
    }
}

private struct DpadCluster: View {
    let onButton: (Int32, Bool) -> Void

    var body: some View {
        VStack(spacing: 4) {
            PadFaceButton(title: "▲", accent: .white) { onButton(0x0001, $0) }
            HStack(spacing: 34) {
                PadFaceButton(title: "◀", accent: .white) { onButton(0x0004, $0) }
                PadFaceButton(title: "▶", accent: .white) { onButton(0x0008, $0) }
            }
            PadFaceButton(title: "▼", accent: .white) { onButton(0x0002, $0) }
        }
    }
}

private struct VirtualThumbstick: View {
    let label: String
    let onMove: (CGFloat, CGFloat) -> Void
    @State private var offset: CGSize = .zero
    private let radius: CGFloat = 44

    var body: some View {
        ZStack {
            Circle()
                .fill(Color.black.opacity(0.35))
                .overlay(Circle().stroke(Color.white.opacity(0.24), lineWidth: 1.2))
                .frame(width: radius * 2, height: radius * 2)

            Circle()
                .fill(AetherPalette.primary.opacity(0.55))
                .overlay(
                    Text(label)
                        .font(.system(size: 11, weight: .bold))
                        .foregroundColor(.white)
                )
                .frame(width: 42, height: 42)
                .offset(offset)
        }
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { val in
                    let dx = val.translation.width
                    let dy = val.translation.height
                    let dist = hypot(dx, dy)
                    let clamped = min(dist, radius)
                    let angle = atan2(dy, dx)
                    let nx = cos(angle) * clamped
                    let ny = sin(angle) * clamped
                    offset = CGSize(width: nx, height: ny)
                    onMove(nx / radius, ny / radius)
                }
                .onEnded { _ in
                    withAnimation(.spring(response: 0.2, dampingFraction: 0.7)) {
                        offset = .zero
                    }
                    onMove(0, 0)
                }
        )
    }
}
