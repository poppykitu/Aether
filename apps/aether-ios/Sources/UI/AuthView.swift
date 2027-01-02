import SwiftUI

struct AuthView: View {
    @ObservedObject var appModel: AetherAppModel
    @State private var showScanner = false
    @State private var showTokenSheet = false
    @State private var showDirectIpSheet = false
    @State private var showSettingsSheet = false
    @State private var tokenInput = ""
    @State private var directIpInput = ""

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 26) {
                headerSection
                heroSection
                if let err = appModel.errorMessage, !err.isEmpty {
                    errorBanner(err)
                }
                actionsSection
                rememberToggleCard
            }
            .padding(.horizontal, 20)
            .padding(.top, 28)
            .padding(.bottom, 36)
        }
        .background(AetherPalette.background.ignoresSafeArea())
        .sheet(isPresented: $showScanner) {
            QrScannerView { raw in
                Task { await appModel.handleScannedQr(raw) }
            }
        }
        .sheet(isPresented: $showTokenSheet) {
            tokenEntrySheet
        }
        .sheet(isPresented: $showDirectIpSheet) {
            directIpSheet
        }
        .sheet(isPresented: $showSettingsSheet) {
            SettingsView(appModel: appModel)
                .preferredColorScheme(.dark)
        }
    }

    private var headerSection: some View {
        HStack(spacing: 12) {
            AetherBrandMark(size: 40)
            Text("Aether")
                .font(.system(size: 22, weight: .bold))
                .foregroundColor(AetherPalette.textPrimary)
            Spacer()
            Button {
                showSettingsSheet = true
            } label: {
                Image(systemName: "slider.horizontal.3")
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundColor(AetherPalette.textPrimary)
                    .frame(width: 38, height: 38)
                    .background(Circle().fill(AetherPalette.surfaceElevated))
            }
            .accessibilityLabel("Cài đặt")
        }
    }

    private var heroSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Điều khiển máy tính\nngay trên iPhone")
                .font(.system(size: 29, weight: .bold))
                .foregroundColor(AetherPalette.textPrimary)
                .lineSpacing(3)
            Text("Truy cập PC Windows mọi lúc với giải mã phần cứng VideoToolbox, Metal 120Hz và độ trễ cực thấp.")
                .font(.system(size: 14))
                .foregroundColor(AetherPalette.textSecondary)
                .lineSpacing(3)
        }
        .padding(.top, 8)
    }

    private func errorBanner(_ message: String) -> some View {
        HStack(spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundColor(AetherPalette.error)
            Text(message)
                .font(.system(size: 13))
                .foregroundColor(AetherPalette.error)
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(AetherPalette.errorContainer)
                .overlay(
                    RoundedRectangle(cornerRadius: 16, style: .continuous)
                        .stroke(AetherPalette.error.opacity(0.28), lineWidth: 1)
                )
        )
    }

    private var actionsSection: some View {
        VStack(spacing: 12) {
            Button {
                showScanner = true
            } label: {
                HStack(spacing: 10) {
                    if appModel.isLoading {
                        ProgressView().tint(AetherPalette.onPrimary)
                    } else {
                        Image(systemName: "qrcode.viewfinder")
                            .font(.system(size: 18, weight: .bold))
                    }
                    Text("Quét mã QR ghép nối từ PC")
                        .font(.system(size: 15, weight: .bold))
                }
                .foregroundColor(AetherPalette.onPrimary)
                .frame(maxWidth: .infinity)
                .frame(height: 54)
                .background(Capsule().fill(AetherPalette.primary))
            }
            .disabled(appModel.isLoading)

            HStack(spacing: 10) {
                Button {
                    directIpInput = appModel.config.directIp
                    showDirectIpSheet = true
                } label: {
                    Label("Kết nối LAN IP", systemImage: "network")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundColor(AetherPalette.textPrimary)
                        .frame(maxWidth: .infinity)
                        .frame(height: 48)
                        .background(
                            RoundedRectangle(cornerRadius: 16, style: .continuous)
                                .fill(AetherPalette.surfaceElevated)
                        )
                }

                Button {
                    showTokenSheet = true
                } label: {
                    Label("Nhập Token", systemImage: "key.fill")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundColor(AetherPalette.textPrimary)
                        .frame(maxWidth: .infinity)
                        .frame(height: 48)
                        .background(
                            RoundedRectangle(cornerRadius: 16, style: .continuous)
                                .fill(AetherPalette.surfaceElevated)
                        )
                }
            }
        }
    }

    private var rememberToggleCard: some View {
        AetherCard {
            Toggle(isOn: Binding(
                get: { appModel.rememberSession },
                set: { appModel.setRememberSession($0) }
            )) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Ghi nhớ phiên đăng nhập")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundColor(AetherPalette.textPrimary)
                    Text("Tự động kết nối lại danh sách PC mỗi khi mở app")
                        .font(.caption)
                        .foregroundColor(AetherPalette.textSecondary)
                }
            }
            .tint(AetherPalette.primary)
        }
    }

    private var tokenEntrySheet: some View {
        NavigationStack {
            VStack(spacing: 16) {
                TextField("Dán device token hoặc Google token", text: $tokenInput, axis: .vertical)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .padding(14)
                    .background(RoundedRectangle(cornerRadius: 14).fill(AetherPalette.surfaceElevated))
                    .foregroundColor(AetherPalette.textPrimary)

                Button {
                    let tok = tokenInput
                    showTokenSheet = false
                    Task { await appModel.signInWithToken(tok, label: "iPhone") }
                } label: {
                    Text("Đăng nhập")
                        .font(.system(size: 15, weight: .bold))
                        .foregroundColor(AetherPalette.onPrimary)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 14)
                        .background(Capsule().fill(AetherPalette.primary))
                }
                Spacer()
            }
            .padding(20)
            .background(AetherPalette.background.ignoresSafeArea())
            .navigationTitle("Đăng nhập bằng Token")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Đóng") { showTokenSheet = false }
                }
            }
        }
        .presentationDetents([.medium])
        .preferredColorScheme(.dark)
    }

    private var directIpSheet: some View {
        NavigationStack {
            VStack(spacing: 16) {
                TextField("Ví dụ: 192.168.50.236:48000", text: $directIpInput)
                    .keyboardType(.numbersAndPunctuation)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .padding(14)
                    .background(RoundedRectangle(cornerRadius: 14).fill(AetherPalette.surfaceElevated))
                    .foregroundColor(AetherPalette.textPrimary)

                Button {
                    showDirectIpSheet = false
                    appModel.connectDirectIp(directIpInput)
                } label: {
                    Text("Kết nối ngay")
                        .font(.system(size: 15, weight: .bold))
                        .foregroundColor(AetherPalette.onPrimary)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 14)
                        .background(Capsule().fill(AetherPalette.primary))
                }
                Spacer()
            }
            .padding(20)
            .background(AetherPalette.background.ignoresSafeArea())
            .navigationTitle("Kết nối trực tiếp LAN IP")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Đóng") { showDirectIpSheet = false }
                }
            }
        }
        .presentationDetents([.medium])
        .preferredColorScheme(.dark)
    }
}
