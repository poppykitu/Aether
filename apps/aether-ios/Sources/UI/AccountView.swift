import SwiftUI

struct AccountView: View {
    @ObservedObject var appModel: AetherAppModel
    @State private var showApproveQr = false

    private var appVersion: String {
        Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "0.2.0"
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 16) {
                    profileCard
                    actionsCard
                    infoCard
                    signOutButton
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 12)
            }
            .background(AetherPalette.background.ignoresSafeArea())
            .navigationTitle("Tài khoản")
            .navigationBarTitleDisplayMode(.large)
        }
        .sheet(isPresented: $showApproveQr) {
            QrScannerView { raw in
                Task { await appModel.handleScannedQr(raw) }
            }
        }
    }

    private var profileCard: some View {
        AetherCard {
            HStack(spacing: 14) {
                AetherBrandMark(size: 46)
                VStack(alignment: .leading, spacing: 4) {
                    Text(appModel.userLabel.isEmpty ? "Tài khoản Aether" : appModel.userLabel)
                        .font(.system(size: 16, weight: .bold))
                        .foregroundColor(AetherPalette.textPrimary)
                        .lineLimit(1)
                    Text("ID thiết bị: \(appModel.prefs.deviceId)")
                        .font(.caption.monospaced())
                        .foregroundColor(AetherPalette.textSecondary)
                }
                Spacer()
            }
        }
    }

    private var actionsCard: some View {
        AetherCard {
            VStack(alignment: .leading, spacing: 12) {
                Text("Xác thực thiết bị khác")
                    .font(.system(size: 13, weight: .bold))
                    .foregroundColor(AetherPalette.textSecondary)

                Button {
                    showApproveQr = true
                } label: {
                    HStack {
                        Image(systemName: "qrcode")
                            .foregroundColor(AetherPalette.primary)
                        Text("Quét QR duyệt đăng nhập cho PC / Mac")
                            .font(.system(size: 14, weight: .semibold))
                            .foregroundColor(AetherPalette.textPrimary)
                        Spacer()
                        Image(systemName: "chevron.right")
                            .font(.caption.bold())
                            .foregroundColor(AetherPalette.textMuted)
                    }
                    .padding(.vertical, 4)
                }
                .buttonStyle(.plain)
            }
        }
    }

    private var infoCard: some View {
        AetherCard {
            VStack(spacing: 10) {
                infoRow("Phiên bản ứng dụng", "Aether iOS v\(appVersion)")
                Divider().background(AetherPalette.border)
                infoRow("Tên thiết bị", appModel.prefs.deviceName)
                Divider().background(AetherPalette.border)
                infoRow("Giao thức truyền", "Noise_XX + Reed-Solomon FEC + UDP P2P")
            }
        }
    }

    private func infoRow(_ title: String, _ value: String) -> some View {
        HStack {
            Text(title).font(.subheadline).foregroundColor(AetherPalette.textSecondary)
            Spacer()
            Text(value).font(.caption.monospaced()).foregroundColor(AetherPalette.textPrimary)
        }
    }

    private var signOutButton: some View {
        Button {
            appModel.signOut()
        } label: {
            Label("Đăng xuất thiết bị", systemImage: "rectangle.portrait.and.arrow.right")
                .font(.system(size: 15, weight: .bold))
                .foregroundColor(AetherPalette.error)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 14)
                .background(
                    RoundedRectangle(cornerRadius: 16, style: .continuous)
                        .fill(AetherPalette.errorContainer)
                )
        }
    }
}
