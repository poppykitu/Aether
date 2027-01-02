import Foundation
import UIKit

final class AetherPrefsStore {
    private let defaults = UserDefaults.standard
    private let kAuthToken = "aether_auth_token"
    private let kUserLabel = "aether_user_label"
    private let kRemember = "aether_remember_session"
    private let kDeviceId = "aether_ios_device_id"
    private let kConfig = "aether_stream_config_v1"
    private let kLanPrefix = "aether_cached_lan_"

    var authToken: String {
        get { defaults.string(forKey: kAuthToken)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? "" }
        set { defaults.set(newValue.trimmingCharacters(in: .whitespacesAndNewlines), forKey: kAuthToken) }
    }

    var userLabel: String {
        get { defaults.string(forKey: kUserLabel) ?? "" }
        set { defaults.set(newValue, forKey: kUserLabel) }
    }

    var rememberSession: Bool {
        get { defaults.object(forKey: kRemember) as? Bool ?? true }
        set { defaults.set(newValue, forKey: kRemember) }
    }

    var deviceId: String {
        if let existing = defaults.string(forKey: kDeviceId), !existing.isEmpty {
            return existing
        }
        let fresh = "ios-\(UUID().uuidString.prefix(8).lowercased())"
        defaults.set(fresh, forKey: kDeviceId)
        return fresh
    }

    var deviceName: String {
        UIDevice.current.name.isEmpty ? "iPhone" : UIDevice.current.name
    }

    func clearSession() {
        defaults.removeObject(forKey: kAuthToken)
        defaults.removeObject(forKey: kUserLabel)
    }

    func cachedLanAddr(for hostId: String) -> String {
        let key = hostId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !key.isEmpty else { return "" }
        return defaults.string(forKey: kLanPrefix + key) ?? ""
    }

    func setCachedLanAddr(_ addr: String, for hostId: String) {
        let key = hostId.trimmingCharacters(in: .whitespacesAndNewlines)
        let val = addr.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !key.isEmpty, !val.isEmpty else { return }
        defaults.set(val, forKey: kLanPrefix + key)
    }

    func loadConfig() -> StreamConfig {
        guard let data = defaults.data(forKey: kConfig),
              let decoded = try? JSONDecoder().decode(StreamConfig.self, from: data) else {
            return StreamConfig()
        }
        return decoded
    }

    func saveConfig(_ config: StreamConfig) {
        if let data = try? JSONEncoder().encode(config) {
            defaults.set(data, forKey: kConfig)
        }
    }
}

@MainActor
final class AetherAppModel: ObservableObject {
    let prefs = AetherPrefsStore()

    @Published var isSignedIn: Bool = false
    @Published var authToken: String = ""
    @Published var userLabel: String = ""
    @Published var rememberSession: Bool = true
    @Published var devices: [HostDevice] = []
    @Published var config: StreamConfig = StreamConfig()
    @Published var isLoading: Bool = false
    @Published var errorMessage: String?
    @Published var statusBanner: String?
    @Published var activeStream: StreamLaunchRequest?

    init() {
        self.config = prefs.loadConfig()
        self.rememberSession = prefs.rememberSession
        let saved = prefs.authToken
        if rememberSession && !saved.isEmpty {
            self.authToken = saved
            self.userLabel = prefs.userLabel.isEmpty ? "Thiết bị đã ghép nối" : prefs.userLabel
            self.isSignedIn = true
        }
    }

    func updateConfig(_ newConfig: StreamConfig) {
        config = newConfig
        prefs.saveConfig(newConfig)
    }

    func setRememberSession(_ value: Bool) {
        rememberSession = value
        prefs.rememberSession = value
    }

    func signInWithToken(_ token: String, label: String) async {
        let clean = token.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty else {
            errorMessage = "Vui lòng nhập mã token hợp lệ."
            return
        }
        isLoading = true
        errorMessage = nil
        let res = await AetherFfiBridge.discoverDevices(signalUrl: config.signalUrl, authToken: clean)
        isLoading = false
        if res.ok {
            authToken = clean
            userLabel = label.isEmpty ? (res.userSub ?? "Tài khoản Aether") : label
            isSignedIn = true
            devices = (res.devices ?? []).filter { $0.isHost }
            if rememberSession {
                prefs.authToken = clean
                prefs.userLabel = userLabel
            }
        } else {
            errorMessage = res.error ?? "Không thể xác thực tài khoản."
        }
    }

    func handleScannedQr(_ raw: String) async {
        errorMessage = nil
        statusBanner = nil
        switch QrPairParser.parseAny(raw) {
        case .failure(let err):
            errorMessage = err.localizedDescription
        case .success(.pair(let payload)):
            await claimPairQr(payload)
        case .success(.login(let payload)):
            await approveLoginQr(payload)
        }
    }

    private func claimPairQr(_ payload: PairUriPayload) async {
        isLoading = true
        var updated = config
        updated.signalUrl = payload.signalUrl
        updated.stunAddr = payload.stunAddr
        updateConfig(updated)

        let res = await AetherFfiBridge.claimPairQr(
            signalUrl: payload.signalUrl,
            pairToken: payload.pairToken,
            deviceId: prefs.deviceId,
            deviceName: prefs.deviceName
        )
        isLoading = false
        if res.ok, let token = res.deviceToken, !token.isEmpty {
            authToken = token
            userLabel = res.userSub?.isEmpty == false ? res.userSub! : payload.hostName
            isSignedIn = true
            devices = (res.devices ?? []).filter { $0.isHost }
            if rememberSession {
                prefs.authToken = token
                prefs.userLabel = userLabel
            }
            statusBanner = "Đã ghép nối với \(payload.hostName)"
        } else {
            errorMessage = res.error ?? "Ghép nối QR thất bại."
        }
    }

    private func approveLoginQr(_ payload: LoginQrPayload) async {
        guard !authToken.isEmpty else {
            errorMessage = "Hãy ghép nối iPhone trước khi duyệt đăng nhập cho máy tính khác."
            return
        }
        isLoading = true
        let res = await AetherFfiBridge.approveLoginQr(
            signalUrl: payload.signalUrl,
            authToken: authToken,
            loginToken: payload.loginToken
        )
        isLoading = false
        if res.ok {
            statusBanner = "Đã duyệt đăng nhập cho \(res.deviceName ?? payload.deviceName)"
        } else {
            errorMessage = res.error ?? "Không duyệt được mã đăng nhập."
        }
    }

    func refreshDevices() async {
        guard !authToken.isEmpty else { return }
        isLoading = true
        errorMessage = nil
        let res = await AetherFfiBridge.discoverDevices(signalUrl: config.signalUrl, authToken: authToken)
        isLoading = false
        if res.ok {
            devices = (res.devices ?? []).filter { $0.isHost }
        } else {
            errorMessage = res.error ?? "Không tải được danh sách máy tính."
        }
    }

    func connectToDevice(_ device: HostDevice, inviteCode: String = "") {
        let cachedLan = prefs.cachedLanAddr(for: device.deviceId)
        activeStream = StreamLaunchRequest(
            targetDeviceId: device.deviceId,
            hostName: device.deviceName,
            directIp: cachedLan,
            inviteCode: inviteCode
        )
    }

    func connectDirectIp(_ rawIp: String) {
        let trimmed = rawIp.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            errorMessage = "Vui lòng nhập địa chỉ IP LAN (ví dụ 192.168.1.50:48000)."
            return
        }
        let endpoint = trimmed.contains(":") ? trimmed : "\(trimmed):48000"
        var updated = config
        updated.directIp = endpoint
        updateConfig(updated)
        activeStream = StreamLaunchRequest(
            targetDeviceId: "",
            hostName: endpoint,
            directIp: endpoint,
            inviteCode: ""
        )
    }

    func signOut() {
        prefs.clearSession()
        authToken = ""
        userLabel = ""
        devices = []
        isSignedIn = false
        errorMessage = nil
        statusBanner = nil
    }
}
