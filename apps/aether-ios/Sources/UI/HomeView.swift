import SwiftUI

struct HomeView: View {
    @ObservedObject var appModel: AetherAppModel
    @State private var showQrScanner = false
    @State private var showInviteSheet = false
    @State private var showDirectIpSheet = false
    @State private var directIpInput = ""

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 18) {
                    quickActionRow
                    if let banner = appModel.statusBanner, !banner.isEmpty {
                        statusBanner(banner)
                    }
                    if let err = appModel.errorMessage, !err.isEmpty {
                        errorBanner(err)
                    }
                    devicesSection
                }
                .padding(.horizontal, 16)
                .padding(.top, 12)
                .padding(.bottom, 28)
            }
            .refreshable {
                await appModel.refreshDevices()
            }
            .background(AetherPalette.background.ignoresSafeArea())
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    HStack(spacing: 9) {
                        AetherBrandMark(size: 28)
                        Text("Aether")
                            .font(.system(size: 20, weight: .bold))
                            .foregroundColor(AetherPalette.textPrimary)
                    }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button {
                        Task { await appModel.refreshDevices() }
                    } label: {
                        if appModel.isLoading {
                            ProgressView().tint(AetherPalette.primary)
                        } else {
                            Image(systemName: "arrow.clockwise")
                                .foregroundColor(AetherPalette.textPrimary)
                        }
                    }
                }
            }
        }
        .task {
            if appModel.devices.isEmpty {
                await appModel.refreshDevices()
            }
        }
        .sheet(isPresented: $showQrScanner) {
            QrScannerView { raw in
                Task { await appModel.handleScannedQr(raw) }
            }
        }
        .sheet(isPresented: $showInviteSheet) {
            InviteConnectSheet { host, code in
                appModel.connectToDevice(host, inviteCode: code)
            }
        }
        .sheet(isPresented: $showDirectIpSheet) {
            DirectIpSheet(directIpInput: $directIpInput) { ip in
                appModel.connectDirectIp(ip)
            }
        }
    }

    private var quickActionRow: some View {
        HStack(spacing: 10) {
            Button {
                showQrScanner = true
            } label: {
                Label("Quét QR", systemImage: "qrcode.viewfinder")
                    .font(.system(size: 14, weight: .bold))
                    .foregroundColor(AetherPalette.onPrimary)
                    .frame(maxWidth: .infinity)
                    .frame(height: 50)
                    .background(Capsule().fill(AetherPalette.primary))
            }

            Button {
                directIpInput = appModel.config.directIp
                showDirectIpSheet = true
            } label: {
                Label("LAN IP", systemImage: "wifi")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundColor(AetherPalette.textPrimary)
                    .frame(height: 50)
                    .padding(.horizontal, 16)
                    .background(
                        RoundedRectangle(cornerRadius: 16, style: .continuous)
                            .fill(AetherPalette.surfaceElevated)
                    )
            }

            Button {
                showInviteSheet = true
            } label: {
                Image(systemName: "person.badge.plus")
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundColor(AetherPalette.textPrimary)
                    .frame(width: 50, height: 50)
                    .background(
                        RoundedRectangle(cornerRadius: 16, style: .continuous)
                            .fill(AetherPalette.surfaceElevated)
                    )
            }
        }
    }

    private var devicesSection: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Máy tính đang trực tuyến")
                    .font(.system(size: 14, weight: .bold))
                    .foregroundColor(AetherPalette.textSecondary)
                Spacer()
                Text("\(appModel.devices.count) máy")
                    .font(.caption.monospaced())
                    .foregroundColor(AetherPalette.textMuted)
            }
            .padding(.horizontal, 4)

            if appModel.devices.isEmpty {
                AetherCard {
                    VStack(spacing: 10) {
                        Image(systemName: "desktopcomputer")
                            .font(.system(size: 32))
                            .foregroundColor(AetherPalette.textMuted)
                        Text("Chưa thấy PC nào đang bật")
                            .font(.system(size: 15, weight: .semibold))
                            .foregroundColor(AetherPalette.textPrimary)
                        Text("Mở Aether trên PC Windows và kéo xuống để làm mới, hoặc kết nối nhanh qua LAN IP.")
                            .font(.caption)
                            .foregroundColor(AetherPalette.textSecondary)
                            .multilineTextAlignment(.center)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 14)
                }
            } else {
                ForEach(appModel.devices) { device in
                    hostDeviceRow(device)
                }
            }
        }
    }

    private func hostDeviceRow(_ device: HostDevice) -> some View {
        let cachedLan = appModel.prefs.cachedLanAddr(for: device.deviceId)
        return Button {
            appModel.connectToDevice(device)
        } label: {
            AetherCard {
                HStack(spacing: 14) {
                    ZStack {
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .fill(AetherPalette.surfaceElevated)
                            .frame(width: 46, height: 46)
                        Image(systemName: "desktopcomputer")
                            .font(.system(size: 20, weight: .semibold))
                            .foregroundColor(AetherPalette.primary)
                    }

                    VStack(alignment: .leading, spacing: 4) {
                        Text(device.deviceName)
                            .font(.system(size: 16, weight: .bold))
                            .foregroundColor(AetherPalette.textPrimary)
                            .lineLimit(1)
                        HStack(spacing: 6) {
                            Circle()
                                .fill(AetherPalette.success)
                                .frame(width: 7, height: 7)
                            Text("Sẵn sàng · \(appModel.config.fps) FPS")
                                .font(.caption)
                                .foregroundColor(AetherPalette.success)
                            if !cachedLan.isEmpty {
                                Text("· LAN")
                                    .font(.caption.bold())
                                    .foregroundColor(AetherPalette.primary)
                            }
                        }
                    }

                    Spacer()

                    Image(systemName: "play.fill")
                        .font(.system(size: 14, weight: .bold))
                        .foregroundColor(AetherPalette.onPrimary)
                        .frame(width: 38, height: 38)
                        .background(Circle().fill(AetherPalette.primary))
                }
            }
        }
        .buttonStyle(.plain)
    }

    private func statusBanner(_ text: String) -> some View {
        HStack(spacing: 8) {
            Image(systemName: "checkmark.circle.fill").foregroundColor(AetherPalette.success)
            Text(text).font(.caption.weight(.semibold)).foregroundColor(AetherPalette.success)
            Spacer()
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 14).fill(AetherPalette.successBg))
    }

    private func errorBanner(_ text: String) -> some View {
        HStack(spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill").foregroundColor(AetherPalette.error)
            Text(text).font(.caption).foregroundColor(AetherPalette.error)
            Spacer()
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 14).fill(AetherPalette.errorContainer))
    }
}
