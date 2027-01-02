import SwiftUI

struct SettingsView: View {
    @ObservedObject var appModel: AetherAppModel
    @State private var showNetworkAdvanced = false

    private var hevcReady: Bool { AetherIosHardwareCaps.supportsHEVC() }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 16) {
                    hardwareSummaryCard
                    imageQualityCard
                    displayCard
                    controlsCard
                    hudCard
                    advancedNetworkCard
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
            }
            .background(AetherPalette.background.ignoresSafeArea())
            .navigationTitle("Cài đặt")
            .navigationBarTitleDisplayMode(.large)
        }
    }

    private var hardwareSummaryCard: some View {
        AetherCard {
            HStack(spacing: 12) {
                Image(systemName: "cpu")
                    .font(.system(size: 20, weight: .semibold))
                    .foregroundColor(AetherPalette.primary)
                VStack(alignment: .leading, spacing: 3) {
                    Text("Giải mã phần cứng VideoToolbox")
                        .font(.system(size: 14, weight: .bold))
                        .foregroundColor(AetherPalette.textPrimary)
                    Text(hevcReady ? "Hỗ trợ HEVC (H.265) · H.264 · Metal 120Hz" : "Hỗ trợ H.264 · Metal")
                        .font(.caption)
                        .foregroundColor(AetherPalette.success)
                }
                Spacer()
            }
        }
    }

    private var imageQualityCard: some View {
        AetherCard {
            VStack(alignment: .leading, spacing: 14) {
                sectionHeader("Hình ảnh & Giải mã")

                labeledPicker("Tốc độ khung hình (FPS)") {
                    Picker("FPS", selection: binding(\.fps)) {
                        Text("60 FPS").tag(60)
                        Text("90 FPS").tag(90)
                        Text("120 FPS").tag(120)
                    }
                    .pickerStyle(.segmented)
                }

                labeledPicker("Bộ giải mã (Codec)") {
                    Picker("Codec", selection: binding(\.codecPref)) {
                        ForEach(CodecPref.allCases) { c in Text(c.label).tag(c) }
                    }
                    .pickerStyle(.segmented)
                }

                labeledPicker("Mức chất lượng") {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 8) {
                            ForEach(QualityPreset.allCases) { q in
                                let selected = appModel.config.qualityPreset == q
                                Button {
                                    var updated = appModel.config
                                    updated.qualityPreset = q
                                    appModel.updateConfig(updated)
                                } label: {
                                    Text(q.label)
                                        .font(.system(size: 12.5, weight: .semibold))
                                        .foregroundColor(selected ? AetherPalette.onPrimary : AetherPalette.textPrimary)
                                        .padding(.horizontal, 12)
                                        .padding(.vertical, 8)
                                        .background(
                                            Capsule()
                                                .fill(selected ? AetherPalette.primary : AetherPalette.surfaceElevated)
                                        )
                                }
                            }
                        }
                    }
                }

                Text(appModel.config.qualityPreset.descriptionText)
                    .font(.caption)
                    .foregroundColor(AetherPalette.textSecondary)

                if appModel.config.qualityPreset == .custom {
                    VStack(alignment: .leading, spacing: 4) {
                        HStack {
                            Text("Băng thông tối đa").font(.subheadline)
                            Spacer()
                            Text("\(appModel.config.customBitrateMbps) Mbps")
                                .font(.caption.monospaced())
                                .foregroundColor(AetherPalette.primary)
                        }
                        Slider(
                            value: Binding(
                                get: { Double(appModel.config.customBitrateMbps) },
                                set: { v in
                                    var c = appModel.config
                                    c.customBitrateMbps = Int(v.rounded())
                                    appModel.updateConfig(c)
                                }
                            ),
                            in: 5...120,
                            step: 5
                        )
                        .tint(AetherPalette.primary)
                    }
                }

                labeledPicker("Tỉ lệ nén luồng truyền") {
                    Picker("Scale", selection: binding(\.streamScale)) {
                        ForEach(StreamScale.allCases) { s in Text(s.label).tag(s) }
                    }
                    .pickerStyle(.segmented)
                }
            }
        }
    }

    private var displayCard: some View {
        AetherCard {
            VStack(alignment: .leading, spacing: 14) {
                sectionHeader("Màn hình ảo (VDD) & Khung hình")
                Toggle("Tự tạo màn hình ảo khớp iPhone", isOn: binding(\.useVdd))
                    .tint(AetherPalette.primary)

                if appModel.config.useVdd {
                    labeledPicker("Độ phân giải VDD") {
                        Picker("Res", selection: binding(\.vddResolution)) {
                            ForEach(VddResolution.allCases) { r in Text(r.label).tag(r) }
                        }
                        .pickerStyle(.segmented)
                    }
                }

                labeledPicker("Tỉ lệ hiển thị trên iPhone") {
                    Picker("Aspect", selection: binding(\.aspectMode)) {
                        ForEach(AspectMode.allCases) { a in Text(a.label).tag(a) }
                    }
                    .pickerStyle(.segmented)
                }
            }
        }
    }

    private var controlsCard: some View {
        AetherCard {
            VStack(alignment: .leading, spacing: 14) {
                sectionHeader("Điều khiển & Tay cầm")
                labeledPicker("Chế độ cảm ứng mặc định") {
                    Picker("Touch", selection: binding(\.touchMode)) {
                        ForEach(TouchInputMode.allCases) { m in Text(m.label).tag(m) }
                    }
                    .pickerStyle(.segmented)
                }

                VStack(alignment: .leading, spacing: 4) {
                    HStack {
                        Text("Độ nhạy Trackpad").font(.subheadline)
                        Spacer()
                        Text(String(format: "%.2fx", appModel.config.trackpadSensitivity))
                            .font(.caption.monospaced())
                            .foregroundColor(AetherPalette.primary)
                    }
                    Slider(value: binding(\.trackpadSensitivity), in: 0.4...3.0, step: 0.05)
                        .tint(AetherPalette.primary)
                }

                Toggle("Hiện tay cầm Xbox ảo khi kết nối", isOn: binding(\.showGamepad))
                    .tint(AetherPalette.primary)
            }
        }
    }

    private var hudCard: some View {
        AetherCard {
            VStack(alignment: .leading, spacing: 10) {
                sectionHeader("Thanh chỉ số hiệu năng (HUD)")
                Toggle("Hiển thị HUD trên màn hình", isOn: binding(\.showHud))
                    .tint(AetherPalette.primary)
                if appModel.config.showHud {
                    Toggle("FPS thực tế", isOn: binding(\.hudShowFps)).tint(AetherPalette.primary)
                    Toggle("Ping mạng (ms)", isOn: binding(\.hudShowNetMs)).tint(AetherPalette.primary)
                    Toggle("Độ trễ khung hình (vid ms)", isOn: binding(\.hudShowVideoMs)).tint(AetherPalette.primary)
                    Toggle("Tỉ lệ mất gói (%)", isOn: binding(\.hudShowLoss)).tint(AetherPalette.primary)
                    Toggle("Tốc độ truyền (Mbps)", isOn: binding(\.hudShowBitrate)).tint(AetherPalette.primary)
                    Toggle("Nhãn Codec", isOn: binding(\.hudShowCodec)).tint(AetherPalette.primary)
                }
            }
        }
    }

    private var advancedNetworkCard: some View {
        AetherCard {
            VStack(alignment: .leading, spacing: 12) {
                Button {
                    withAnimation(AetherPalette.smoothSpring) { showNetworkAdvanced.toggle() }
                } label: {
                    HStack {
                        sectionHeader("Mạng nâng cao (LAN / Signaling / STUN)")
                        Spacer()
                        Image(systemName: showNetworkAdvanced ? "chevron.up" : "chevron.down")
                            .font(.caption.bold())
                            .foregroundColor(AetherPalette.textSecondary)
                    }
                }
                .buttonStyle(.plain)

                if showNetworkAdvanced {
                    fieldRow("IP LAN ưu tiên (tuỳ chọn)", text: binding(\.directIp), placeholder: "192.168.50.236:48000")
                    fieldRow("Signaling URL", text: binding(\.signalUrl), placeholder: AetherDefaults.signalUrl)
                    fieldRow("STUN Server", text: binding(\.stunAddr), placeholder: AetherDefaults.stunAddr)
                }
            }
        }
    }

    private func fieldRow(_ label: String, text: Binding<String>, placeholder: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label).font(.caption).foregroundColor(AetherPalette.textSecondary)
            TextField(placeholder, text: text)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .font(.system(size: 13, design: .monospaced))
                .padding(10)
                .background(RoundedRectangle(cornerRadius: 10).fill(AetherPalette.surfaceInset))
                .foregroundColor(AetherPalette.textPrimary)
        }
    }

    private func sectionHeader(_ text: String) -> some View {
        Text(text)
            .font(.system(size: 13, weight: .bold))
            .foregroundColor(AetherPalette.textSecondary)
    }

    private func labeledPicker<Content: View>(_ label: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label)
                .font(.caption)
                .foregroundColor(AetherPalette.textSecondary)
            content()
        }
    }

    private func binding<T>(_ keyPath: WritableKeyPath<StreamConfig, T>) -> Binding<T> {
        Binding(
            get: { appModel.config[keyPath: keyPath] },
            set: { val in
                var updated = appModel.config
                updated[keyPath: keyPath] = val
                appModel.updateConfig(updated)
            }
        )
    }
}
