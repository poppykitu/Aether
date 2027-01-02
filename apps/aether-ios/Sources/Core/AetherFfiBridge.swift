import Foundation
import UIKit

struct DiscoverResult: Decodable {
    let ok: Bool
    let userSub: String?
    let devices: [HostDevice]?
    let error: String?

    enum CodingKeys: String, CodingKey {
        case ok, devices, error
        case userSub = "user_sub"
    }
}

struct PairClaimResult: Decodable {
    let ok: Bool
    let deviceToken: String?
    let userSub: String?
    let hostDeviceId: String?
    let devices: [HostDevice]?
    let error: String?

    enum CodingKeys: String, CodingKey {
        case ok, devices, error
        case deviceToken = "device_token"
        case userSub = "user_sub"
        case hostDeviceId = "host_device_id"
    }
}

struct LoginApproveResult: Decodable {
    let ok: Bool
    let deviceId: String?
    let deviceName: String?
    let error: String?

    enum CodingKeys: String, CodingKey {
        case ok, error
        case deviceId = "device_id"
        case deviceName = "device_name"
    }
}

enum AetherFfiBridge {
    private static func consumeString(_ ptr: UnsafeMutablePointer<CChar>?) -> String {
        guard let ptr else { return "" }
        defer { aether_ios_free_string(ptr) }
        return String(cString: ptr)
    }

    static func buildCapsJson(
        config: StreamConfig,
        nativeWidth: Int,
        nativeHeight: Int,
        displayIndex: Int32 = -1
    ) -> String {
        let hevcHw = AetherIosHardwareCaps.supportsHEVC()
        let allowHevc: Bool
        switch config.codecPref {
        case .h264: allowHevc = false
        case .hevc, .auto: allowHevc = hevcHw
        }
        let dims = config.useVdd
            ? config.vddResolution.dimensions(nativeW: nativeWidth, nativeH: nativeHeight)
            : (nativeWidth, nativeHeight)
        let ptr = aether_ios_build_caps_json(
            allowHevc,
            true,
            false,
            false,
            Int32(dims.0),
            Int32(dims.1),
            Int32(config.fps),
            config.useVdd,
            Int32(config.effectiveMaxBitrateKbps()),
            Int32(config.streamScale.percent),
            displayIndex
        )
        return consumeString(ptr)
    }

    static func discoverDevices(signalUrl: String, authToken: String) async -> DiscoverResult {
        await Task.detached(priority: .userInitiated) {
            let raw = signalUrl.withCString { u in
                authToken.withCString { t in
                    consumeString(aether_ios_discover_devices(u, t))
                }
            }
            if let data = raw.data(using: .utf8),
               let parsed = try? JSONDecoder().decode(DiscoverResult.self, from: data) {
                return parsed
            }
            return DiscoverResult(ok: false, userSub: nil, devices: nil, error: "Phản hồi Signaling không hợp lệ")
        }.value
    }

    static func claimPairQr(
        signalUrl: String,
        pairToken: String,
        deviceId: String,
        deviceName: String
    ) async -> PairClaimResult {
        await Task.detached(priority: .userInitiated) {
            let raw = signalUrl.withCString { u in
                pairToken.withCString { p in
                    deviceId.withCString { did in
                        deviceName.withCString { dname in
                            consumeString(aether_ios_claim_pair_qr(u, p, did, dname))
                        }
                    }
                }
            }
            if let data = raw.data(using: .utf8),
               let parsed = try? JSONDecoder().decode(PairClaimResult.self, from: data) {
                return parsed
            }
            return PairClaimResult(
                ok: false, deviceToken: nil, userSub: nil,
                hostDeviceId: nil, devices: nil, error: "Không đọc được phản hồi ghép nối QR"
            )
        }.value
    }

    static func approveLoginQr(signalUrl: String, authToken: String, loginToken: String) async -> LoginApproveResult {
        await Task.detached(priority: .userInitiated) {
            let raw = signalUrl.withCString { u in
                authToken.withCString { t in
                    loginToken.withCString { lt in
                        consumeString(aether_ios_approve_login_qr(u, t, lt))
                    }
                }
            }
            if let data = raw.data(using: .utf8),
               let parsed = try? JSONDecoder().decode(LoginApproveResult.self, from: data) {
                return parsed
            }
            return LoginApproveResult(ok: false, deviceId: nil, deviceName: nil, error: "Phản hồi duyệt đăng nhập lỗi")
        }.value
    }
}
