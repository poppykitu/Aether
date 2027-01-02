import SwiftUI
import UIKit

struct StreamSessionView: View {
    let request: StreamLaunchRequest
    @ObservedObject var appModel: AetherAppModel
    let onClose: () -> Void

    @StateObject private var controller = StreamSessionController()
    @State private var localConfig = StreamConfig()
    @State private var menuOpen = false
    @State private var logsOpen = false
    @State private var showKeyboard = false

    var body: some View {
        ZStack {
            AetherPalette.streamBackdrop.ignoresSafeArea()

            StreamTouchOverlayView(
                metalView: controller.metalView,
                touchMode: localConfig.touchMode,
                trackpadSensitivity: localConfig.trackpadSensitivity,
                showKeyboard: $showKeyboard
            )
            .ignoresSafeArea()

            if localConfig.showGamepad && controller.handshakeStage >= 3 {
                VirtualGamepadOverlay()
            }

            topControlBar

            if showKeyboard {
                keyboardShortcutBar
            }

            if controller.handshakeStage < 3 || controller.reconnectFailed {
                connectionOverlay
                    .transition(.opacity)
            }
        }
        .statusBarHidden(true)
        .persistentSystemOverlays(.hidden)
        .onAppear {
            localConfig = appModel.config
            AppOrientationLock.shared.setLandscapeLocked(true)
            controller.start(request: request, appModel: appModel)
        }
        .onDisappear {
            controller.stop()
            AppOrientationLock.shared.setLandscapeLocked(false)
        }
        .sheet(isPresented: $menuOpen) {
            InSessionMenuSheet(
                hostName: request.hostName,
                controller: controller,
                config: $localConfig,
                showKeyboard: $showKeyboard,
                showLogs: $logsOpen,
                onDisconnect: {
                    controller.stop()
                    onClose()
                }
            )
            .presentationDetents([.medium, .large])
            .presentationDragIndicator(.visible)
        }
        .sheet(isPresented: $logsOpen) {
            StreamLogSheet(logs: controller.logs)
        }
    }

    private var topControlBar: some View {
        VStack {
            HStack(alignment: .center, spacing: 10) {
                Button {
                    menuOpen = true
                } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "slider.horizontal.3")
                            .font(.system(size: 13, weight: .semibold))
                        Text("Menu")
                            .font(.system(size: 12, weight: .bold))
                    }
                    .foregroundColor(AetherPalette.textPrimary)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 7)
                    .background(
                        Capsule()
                            .fill(Color.black.opacity(0.6))
                            .overlay(Capsule().stroke(Color.white.opacity(0.18), lineWidth: 1))
                    )
                }

                if localConfig.showHud && controller.handshakeStage >= 3 {
                    StreamHudOverlay(metrics: controller.metrics, config: localConfig)
                }

                Spacer()

                if showKeyboard {
                    Button {
                        showKeyboard = false
                    } label: {
                        Image(systemName: "keyboard.chevron.compact.down")
                            .font(.system(size: 14, weight: .semibold))
                            .foregroundColor(AetherPalette.textPrimary)
                            .padding(8)
                            .background(Circle().fill(Color.black.opacity(0.65)))
                    }
                }
            }
            .padding(.horizontal, 16)
            .padding(.top, 10)

            Spacer()
        }
    }

    private var keyboardShortcutBar: some View {
        VStack {
            Spacer()
            HStack(spacing: 8) {
                keyPill("Esc") { KeyScancodeMap.sendTap(scancode: KeyScancodeMap.scEsc) }
                keyPill("Tab") { KeyScancodeMap.sendTap(scancode: KeyScancodeMap.scTab) }
                keyPill("Win") { KeyScancodeMap.sendTap(scancode: KeyScancodeMap.scWin, extended: true) }
                keyPill("Alt+Tab") {
                    KeyScancodeMap.sendCombo([(KeyScancodeMap.scAlt, false), (KeyScancodeMap.scTab, false)])
                }
                keyPill("Del") { KeyScancodeMap.sendTap(scancode: KeyScancodeMap.scDelete, extended: true) }
                Spacer()
                keyPill("Ẩn phím") { showKeyboard = false }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .background(Color.black.opacity(0.78))
        }
    }

    private func keyPill(_ label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(label)
                .font(.system(size: 12, weight: .semibold, design: .monospaced))
                .foregroundColor(.white)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(RoundedRectangle(cornerRadius: 8).fill(AetherPalette.surfaceElevated))
        }
    }

    private var connectionOverlay: some View {
        ZStack {
            AetherPalette.background.opacity(0.92).ignoresSafeArea()
            VStack(spacing: 18) {
                AetherBrandMark(size: 52)
                Text(request.hostName)
                    .font(.system(size: 20, weight: .bold))
                    .foregroundColor(AetherPalette.textPrimary)

                if controller.reconnectFailed {
                    Text(controller.errorMessage ?? "Mất kết nối tới máy tính.")
                        .font(.subheadline)
                        .foregroundColor(AetherPalette.error)
                        .multilineTextAlignment(.center)
                        .padding(.horizontal, 28)

                    HStack(spacing: 12) {
                        Button("Thử kết nối lại") { controller.retryNow() }
                            .font(.system(size: 14, weight: .bold))
                            .foregroundColor(AetherPalette.onPrimary)
                            .padding(.horizontal, 20)
                            .padding(.vertical, 12)
                            .background(Capsule().fill(AetherPalette.primary))

                        Button("Xem Log") { logsOpen = true }
                            .font(.system(size: 14, weight: .semibold))
                            .foregroundColor(AetherPalette.textPrimary)
                            .padding(.horizontal, 18)
                            .padding(.vertical, 12)
                            .background(Capsule().fill(AetherPalette.surfaceElevated))

                        Button("Đóng") {
                            controller.stop()
                            onClose()
                        }
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundColor(AetherPalette.textSecondary)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 12)
                    }
                } else {
                    ProgressView()
                        .progressViewStyle(.circular)
                        .tint(AetherPalette.primary)
                        .scaleEffect(1.15)

                    Text(stageText)
                        .font(.subheadline)
                        .foregroundColor(AetherPalette.textSecondary)

                    HStack(spacing: 12) {
                        Button("Xem Log") { logsOpen = true }
                            .font(.caption.bold())
                            .foregroundColor(AetherPalette.primary)
                        Button("Hủy") {
                            controller.stop()
                            onClose()
                        }
                        .font(.caption.bold())
                        .foregroundColor(AetherPalette.error)
                    }
                    .padding(.top, 4)
                }
            }
        }
    }

    private var stageText: String {
        if controller.reconnectAttempt > 1 {
            return "Đang thử kết nối lại (lần \(controller.reconnectAttempt)/3)…"
        }
        switch controller.handshakeStage {
        case 0: return "Đang tìm đường P2P & đục lỗ NAT…"
        case 1: return "Đang xác thực mã hóa Noise_XX…"
        case 2: return "Đang chờ khung hình đầu tiên (\(controller.metrics.codecLabel))…"
        default: return "Đã kết nối"
        }
    }
}

private struct StreamLogSheet: View {
    let logs: [String]
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 4) {
                    ForEach(Array(logs.enumerated()), id: \.offset) { _, line in
                        Text(line)
                            .font(.system(size: 11, design: .monospaced))
                            .foregroundColor(line.contains("ERROR") ? AetherPalette.error : AetherPalette.textSecondary)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
                .padding(14)
            }
            .background(AetherPalette.background.ignoresSafeArea())
            .navigationTitle("Log phiên kết nối")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Button("Sao chép") {
                        UIPasteboard.general.string = logs.joined(separator: "\n")
                    }
                    .foregroundColor(AetherPalette.primary)
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Đóng") { dismiss() }
                        .foregroundColor(AetherPalette.textPrimary)
                }
            }
        }
        .preferredColorScheme(.dark)
    }
}
