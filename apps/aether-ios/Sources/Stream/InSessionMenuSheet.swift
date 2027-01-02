import SwiftUI

struct InSessionMenuSheet: View {
    let hostName: String
    @ObservedObject var controller: StreamSessionController
    @Binding var config: StreamConfig
    @Binding var showKeyboard: Bool
    @Binding var showLogs: Bool
    let onDisconnect: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 16) {
                    quickActionsCard
                    displayPickerCard
                    streamQualityCard
                    inputAndHudCard
                    shortcutKeysCard
                    disconnectCard
                }
                .padding(16)
            }
            .background(AetherPalette.background.ignoresSafeArea())
            .navigationTitle(hostName)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Xong") { dismiss() }
                        .foregroundColor(AetherPalette.primary)
                }
            }
        }
        .preferredColorScheme(.dark)
    }

    private var quickActionsCard: some View {
        AetherCard {
            VStack(alignment: .leading, spacing: 12) {
                sectionTitle("Thao tác nhanh")
                LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible()), GridItem(.flexible())], spacing: 10) {
                    actionTile(icon: "keyboard", label: "Bàn phím", active: showKeyboard) {
                        showKeyboard.toggle()
                        dismiss()
                    }
                    actionTile(
                        icon: config.touchMode == .trackpad ? "hand.draw" : "hand.tap",
                        label: config.touchMode.label,
                        active: config.touchMode == .trackpad
                    ) {
                        var c = config
                        c.touchMode = (c.touchMode == .directTouch) ? .trackpad : .directTouch
                        updateConfig(c)
                    }
                    actionTile(icon: "gamecontroller", label: "Tay cầm ảo", active: config.showGamepad) {
                        var c = config
                        c.showGamepad.toggle()
                        updateConfig(c)
                    }
                    actionTile(icon: controller.micEnabled ? "mic.fill" : "mic.slash", label: "Micro", active: controller.micEnabled) {
                        controller.toggleMic()
                    }
                    actionTile(icon: config.audioMuted ? "speaker.slash.fill" : "speaker.wave.2.fill", label: config.audioMuted ? "Đã tắt loa" : "Âm thanh", active: !config.audioMuted) {
                        var c = config
                        c.audioMuted.toggle()
                        updateConfig(c)
                    }
                    actionTile(icon: "arrow.clockwise.circle", label: "Làm mới ảnh", active: false) {
                        controller.requestKeyframe()
                    }
                }
            }
        }
    }

    private var displayPickerCard: some View {
        AetherCard {
            VStack(alignment: .leading, spacing: 10) {
                sectionTitle("Chọn màn hình PC (Chuyển tức thì)")
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        displayPill(title: "Màn hình ảo (VDD)", index: -1)
                        ForEach(controller.hostDisplays) { disp in
                            let suffix = disp.isPrimary ? " ★" : ""
                            displayPill(
                                title: "\(disp.name) (\(disp.width)×\(disp.height))\(suffix)",
                                index: Int32(disp.outputIndex)
                            )
                        }
                    }
                }
            }
        }
    }

    private func displayPill(title: String, index: Int32) -> some View {
        let selected = controller.activeDisplayIndex == index
        return Button {
            controller.switchHostDisplay(to: index)
        } label: {
            Text(title)
                .font(.system(size: 12, weight: .semibold))
                .foregroundColor(selected ? AetherPalette.onPrimary : AetherPalette.textPrimary)
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(
                    Capsule()
                        .fill(selected ? AetherPalette.primary : AetherPalette.surfaceElevated)
                )
        }
    }

    private var streamQualityCard: some View {
        AetherCard {
            VStack(alignment: .leading, spacing: 14) {
                sectionTitle("Chất lượng hình ảnh")

                VStack(alignment: .leading, spacing: 6) {
                    Text("Tần số quét (FPS)").font(.caption).foregroundColor(AetherPalette.textSecondary)
                    Picker("FPS", selection: Binding(
                        get: { config.fps },
                        set: { fps in var c = config; c.fps = fps; updateConfig(c) }
                    )) {
                        Text("60 FPS").tag(60)
                        Text("90 FPS").tag(90)
                        Text("120 FPS").tag(120)
                    }
                    .pickerStyle(.segmented)
                }

                VStack(alignment: .leading, spacing: 6) {
                    Text("Bộ giải mã (Codec)").font(.caption).foregroundColor(AetherPalette.textSecondary)
                    Picker("Codec", selection: Binding(
                        get: { config.codecPref },
                        set: { p in var c = config; c.codecPref = p; updateConfig(c) }
                    )) {
                        ForEach(CodecPref.allCases) { p in Text(p.label).tag(p) }
                    }
                    .pickerStyle(.segmented)
                }

                VStack(alignment: .leading, spacing: 6) {
                    Text("Mức băng thông").font(.caption).foregroundColor(AetherPalette.textSecondary)
                    Picker("Preset", selection: Binding(
                        get: { config.qualityPreset },
                        set: { q in var c = config; c.qualityPreset = q; updateConfig(c) }
                    )) {
                        ForEach([QualityPreset.auto, .low, .balanced, .high]) { q in
                            Text(q.label).tag(q)
                        }
                    }
                    .pickerStyle(.segmented)
                }

                VStack(alignment: .leading, spacing: 6) {
                    Text("Tỉ lệ khung hình").font(.caption).foregroundColor(AetherPalette.textSecondary)
                    Picker("Aspect", selection: Binding(
                        get: { config.aspectMode },
                        set: { a in var c = config; c.aspectMode = a; updateConfig(c) }
                    )) {
                        ForEach(AspectMode.allCases) { a in Text(a.label).tag(a) }
                    }
                    .pickerStyle(.segmented)
                }
            }
        }
    }

    private var inputAndHudCard: some View {
        AetherCard {
            VStack(alignment: .leading, spacing: 12) {
                sectionTitle("HUD & Độ nhạy Trackpad")
                Toggle("Hiển thị thanh chỉ số HUD", isOn: Binding(
                    get: { config.showHud },
                    set: { v in var c = config; c.showHud = v; updateConfig(c) }
                ))
                .tint(AetherPalette.primary)

                VStack(alignment: .leading, spacing: 4) {
                    HStack {
                        Text("Độ nhạy Trackpad").font(.subheadline)
                        Spacer()
                        Text(String(format: "%.2fx", config.trackpadSensitivity))
                            .font(.caption.monospaced())
                            .foregroundColor(AetherPalette.primary)
                    }
                    Slider(value: Binding(
                        get: { config.trackpadSensitivity },
                        set: { v in var c = config; c.trackpadSensitivity = v; updateConfig(c) }
                    ), in: 0.4...3.0, step: 0.05)
                    .tint(AetherPalette.primary)
                }
            }
        }
    }

    private var shortcutKeysCard: some View {
        AetherCard {
            VStack(alignment: .leading, spacing: 10) {
                sectionTitle("Phím tắt Windows nhanh")
                HStack(spacing: 8) {
                    shortcutButton("Esc") { KeyScancodeMap.sendTap(scancode: KeyScancodeMap.scEsc) }
                    shortcutButton("Win") { KeyScancodeMap.sendTap(scancode: KeyScancodeMap.scWin, extended: true) }
                    shortcutButton("Alt+Tab") {
                        KeyScancodeMap.sendCombo([(KeyScancodeMap.scAlt, false), (KeyScancodeMap.scTab, false)])
                    }
                    shortcutButton("Ctrl+Alt+Del") {
                        KeyScancodeMap.sendCombo([
                            (KeyScancodeMap.scCtrl, false),
                            (KeyScancodeMap.scAlt, false),
                            (KeyScancodeMap.scDelete, true),
                        ])
                    }
                }
            }
        }
    }

    private var disconnectCard: some View {
        HStack(spacing: 10) {
            Button {
                dismiss()
                showLogs = true
            } label: {
                Label("Xem Log", systemImage: "doc.text")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundColor(AetherPalette.textPrimary)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 13)
                    .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(AetherPalette.surfaceElevated))
            }

            Button {
                dismiss()
                onDisconnect()
            } label: {
                Label("Ngắt kết nối", systemImage: "power")
                    .font(.system(size: 14, weight: .bold))
                    .foregroundColor(AetherPalette.error)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 13)
                    .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(AetherPalette.errorContainer))
            }
        }
    }

    private func actionTile(icon: String, label: String, active: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            VStack(spacing: 6) {
                Image(systemName: icon)
                    .font(.system(size: 18, weight: .semibold))
                Text(label)
                    .font(.system(size: 11, weight: .semibold))
                    .lineLimit(1)
            }
            .foregroundColor(active ? AetherPalette.onPrimary : AetherPalette.textPrimary)
            .frame(maxWidth: .infinity)
            .padding(.vertical, 12)
            .background(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(active ? AetherPalette.primary : AetherPalette.surfaceElevated)
            )
        }
    }

    private func shortcutButton(_ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.system(size: 11, weight: .semibold, design: .monospaced))
                .foregroundColor(AetherPalette.textPrimary)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 9)
                .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(AetherPalette.surfaceElevated))
        }
    }

    private func sectionTitle(_ title: String) -> some View {
        Text(title)
            .font(.system(size: 13, weight: .bold))
            .foregroundColor(AetherPalette.textSecondary)
    }

    private func updateConfig(_ newConfig: StreamConfig) {
        config = newConfig
        controller.applyConfig(newConfig)
    }
}
