import Foundation

enum AetherDefaults {
    static let signalUrl = "https://bwfoyyxgiqpsdjkfniml.supabase.co"
    static let stunAddr = "stun.l.google.com:19302"
    static let devToken = "dev:owner"
}

struct HostDevice: Identifiable, Codable, Equatable, Hashable {
    let deviceId: String
    let deviceName: String
    let ownerSub: String
    let isHost: Bool

    var id: String { deviceId }

    enum CodingKeys: String, CodingKey {
        case deviceId = "device_id"
        case deviceName = "device_name"
        case ownerSub = "owner_sub"
        case isHost = "is_host"
    }

    init(deviceId: String, deviceName: String, ownerSub: String = "", isHost: Bool = true) {
        self.deviceId = deviceId
        self.deviceName = deviceName
        self.ownerSub = ownerSub
        self.isHost = isHost
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.deviceId = try c.decodeIfPresent(String.self, forKey: .deviceId) ?? ""
        self.deviceName = try c.decodeIfPresent(String.self, forKey: .deviceName) ?? deviceId
        self.ownerSub = try c.decodeIfPresent(String.self, forKey: .ownerSub) ?? ""
        self.isHost = try c.decodeIfPresent(Bool.self, forKey: .isHost) ?? true
    }
}

struct HostDisplayInfo: Identifiable, Codable, Equatable {
    let outputIndex: UInt32
    let name: String
    let width: UInt32
    let height: UInt32
    let isPrimary: Bool

    var id: UInt32 { outputIndex }

    enum CodingKeys: String, CodingKey {
        case outputIndex = "output_index"
        case name, width, height
        case isPrimary = "is_primary"
    }
}

struct PairUriPayload: Equatable {
    let signalUrl: String
    let stunAddr: String
    let pairToken: String
    let hostId: String
    let hostName: String
}

struct LoginQrPayload: Equatable {
    let signalUrl: String
    let stunAddr: String
    let loginToken: String
    let deviceId: String
    let deviceName: String
}

enum QrPayload: Equatable {
    case pair(PairUriPayload)
    case login(LoginQrPayload)
}

enum QrPairParser {
    static func parseAny(_ raw: String) -> Result<QrPayload, NSError> {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let comps = URLComponents(string: trimmed),
              comps.scheme?.lowercased() == "aether" else {
            return .failure(makeErr("Mã QR không đúng định dạng Aether"))
        }
        let host = comps.host?.lowercased() ?? ""
        var params: [String: String] = [:]
        for item in comps.queryItems ?? [] {
            params[item.name] = item.value ?? ""
        }
        let signal = nonEmpty(params["signal"], fallback: AetherDefaults.signalUrl)
        let stun = nonEmpty(params["stun"], fallback: AetherDefaults.stunAddr)
        let token = (params["token"] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        guard !token.isEmpty else {
            return .failure(makeErr("Thiếu token xác thực trong mã QR"))
        }
        if host == "pair" {
            return .success(.pair(PairUriPayload(
                signalUrl: signal,
                stunAddr: stun,
                pairToken: token,
                hostId: params["host_id"] ?? "",
                hostName: nonEmpty(params["host_name"], fallback: "Máy tính Windows")
            )))
        }
        if host == "login" {
            return .success(.login(LoginQrPayload(
                signalUrl: signal,
                stunAddr: stun,
                loginToken: token,
                deviceId: params["device_id"] ?? "",
                deviceName: nonEmpty(params["device_name"], fallback: "Máy tính Windows")
            )))
        }
        return .failure(makeErr("Loại mã QR Aether không được hỗ trợ"))
    }

    private static func nonEmpty(_ value: String?, fallback: String) -> String {
        let t = (value ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        return t.isEmpty ? fallback : t
    }

    private static func makeErr(_ msg: String) -> NSError {
        NSError(domain: "AetherQr", code: 1, userInfo: [NSLocalizedDescriptionKey: msg])
    }
}

enum CodecPref: String, Codable, CaseIterable, Identifiable {
    case auto, hevc, h264
    var id: String { rawValue }
    var label: String {
        switch self {
        case .auto: return "Tự động"
        case .hevc: return "HEVC"
        case .h264: return "H.264"
        }
    }
}

enum VddResolution: String, Codable, CaseIterable, Identifiable {
    case native, qhd, fhd, hd
    var id: String { rawValue }
    var label: String {
        switch self {
        case .native: return "Theo máy"
        case .qhd: return "1440p"
        case .fhd: return "1080p"
        case .hd: return "720p"
        }
    }
    func dimensions(nativeW: Int, nativeH: Int) -> (Int, Int) {
        switch self {
        case .native: return (max(1280, nativeW), max(720, nativeH))
        case .qhd: return (2560, 1440)
        case .fhd: return (1920, 1080)
        case .hd: return (1280, 720)
        }
    }
}

enum QualityPreset: String, Codable, CaseIterable, Identifiable {
    case auto, low, balanced, high, custom
    var id: String { rawValue }
    var label: String {
        switch self {
        case .auto: return "Tự động"
        case .low: return "Tiết kiệm"
        case .balanced: return "Cân bằng"
        case .high: return "Sắc nét"
        case .custom: return "Nâng cao"
        }
    }
    var targetMbps: Int? {
        switch self {
        case .auto, .custom: return nil
        case .low: return 8
        case .balanced: return 20
        case .high: return 45
        }
    }
    var descriptionText: String {
        switch self {
        case .auto: return "Tự điều chỉnh băng thông theo độ ổn định mạng."
        case .low: return "Giới hạn ~8 Mbps, ưu tiên độ mượt khi dùng 4G/5G."
        case .balanced: return "Cân bằng độ nét và độ trễ (~20 Mbps)."
        case .high: return "Giữ chi tiết cao (~45 Mbps) trên Wi-Fi 5/6."
        case .custom: return "Tự chọn giới hạn tối đa từ 5 đến 120 Mbps."
        }
    }
}

enum StreamScale: String, Codable, CaseIterable, Identifiable {
    case auto, p100, p75, p50
    var id: String { rawValue }
    var label: String {
        switch self {
        case .auto: return "Tự động"
        case .p100: return "100%"
        case .p75: return "75%"
        case .p50: return "50%"
        }
    }
    var percent: Int {
        switch self {
        case .auto: return 75
        case .p100: return 100
        case .p75: return 75
        case .p50: return 50
        }
    }
}

enum TouchInputMode: String, Codable, CaseIterable, Identifiable {
    case directTouch, trackpad
    var id: String { rawValue }
    var label: String {
        switch self {
        case .directTouch: return "Chạm trực tiếp"
        case .trackpad: return "Trackpad"
        }
    }
}

enum AspectMode: String, Codable, CaseIterable, Identifiable {
    case fit, fill
    var id: String { rawValue }
    var label: String {
        switch self {
        case .fit: return "Vừa màn hình"
        case .fill: return "Lấp đầy"
        }
    }
}

struct StreamConfig: Codable, Equatable {
    var fps: Int = 120
    var codecPref: CodecPref = .auto
    var qualityPreset: QualityPreset = .auto
    var customBitrateMbps: Int = 35
    var useVdd: Bool = true
    var vddResolution: VddResolution = .native
    var streamScale: StreamScale = .auto
    var touchMode: TouchInputMode = .directTouch
    var aspectMode: AspectMode = .fit
    var trackpadSensitivity: Double = 1.25
    var showGamepad: Bool = false
    var showHud: Bool = true
    var hudShowFps: Bool = true
    var hudShowNetMs: Bool = true
    var hudShowVideoMs: Bool = true
    var hudShowLoss: Bool = true
    var hudShowBitrate: Bool = false
    var hudShowCodec: Bool = true
    var audioMuted: Bool = false
    var directIp: String = ""
    var signalUrl: String = AetherDefaults.signalUrl
    var stunAddr: String = AetherDefaults.stunAddr

    func effectiveMaxBitrateKbps() -> Int {
        switch qualityPreset {
        case .auto: return 0
        case .custom: return min(120, max(5, customBitrateMbps)) * 1000
        default: return (qualityPreset.targetMbps ?? 20) * 1000
        }
    }
}

struct StreamLaunchRequest: Identifiable, Equatable {
    let id = UUID()
    let targetDeviceId: String
    let hostName: String
    let directIp: String
    let inviteCode: String
}

struct StreamMetrics: Equatable {
    var fps: Int = 0
    var rttMs: Float = -1
    var videoMs: Float = -1
    var jitterMs: Float = 0
    var lossPct: Float = 0
    var bitrateKbps: Int = 0
    var codecLabel: String = "Đang đàm phán"
    var width: Int = 0
    var height: Int = 0
}
