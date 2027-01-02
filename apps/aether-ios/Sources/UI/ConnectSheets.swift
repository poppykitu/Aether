import SwiftUI

struct DirectIpSheet: View {
    @Binding var directIpInput: String
    let onConnect: (String) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            VStack(spacing: 16) {
                TextField("192.168.50.236:48000", text: $directIpInput)
                    .keyboardType(.numbersAndPunctuation)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .padding(14)
                    .background(RoundedRectangle(cornerRadius: 14).fill(AetherPalette.surfaceElevated))
                    .foregroundColor(AetherPalette.textPrimary)

                Button {
                    dismiss()
                    onConnect(directIpInput)
                } label: {
                    Text("Kết nối LAN trực tiếp")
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
            .navigationTitle("Kết nối bằng IP LAN")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Đóng") { dismiss() }
                }
            }
        }
        .presentationDetents([.medium])
        .preferredColorScheme(.dark)
    }
}

struct InviteConnectSheet: View {
    @State private var hostId = ""
    @State private var inviteCode = ""
    let onConnect: (HostDevice, String) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            VStack(spacing: 14) {
                TextField("ID máy tính (ví dụ: win-pc)", text: $hostId)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .padding(14)
                    .background(RoundedRectangle(cornerRadius: 14).fill(AetherPalette.surfaceElevated))
                    .foregroundColor(AetherPalette.textPrimary)

                TextField("Mã mời (Invite code)", text: $inviteCode)
                    .textInputAutocapitalization(.characters)
                    .autocorrectionDisabled()
                    .padding(14)
                    .background(RoundedRectangle(cornerRadius: 14).fill(AetherPalette.surfaceElevated))
                    .foregroundColor(AetherPalette.textPrimary)

                Button {
                    let cleanId = hostId.trimmingCharacters(in: .whitespacesAndNewlines)
                    let cleanCode = inviteCode.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !cleanId.isEmpty else { return }
                    dismiss()
                    onConnect(HostDevice(deviceId: cleanId, deviceName: cleanId), cleanCode)
                } label: {
                    Text("Kết nối bằng mã mời")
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
            .navigationTitle("Vào máy bạn bè")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Đóng") { dismiss() }
                }
            }
        }
        .presentationDetents([.medium])
        .preferredColorScheme(.dark)
    }
}
