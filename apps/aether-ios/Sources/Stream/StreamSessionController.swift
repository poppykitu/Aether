import Foundation
import UIKit

final class StreamSessionController: ObservableObject {
    @Published var handshakeStage: Int = 0
    @Published var metrics = StreamMetrics()
    @Published var hostDisplays: [HostDisplayInfo] = []
    @Published var activeDisplayIndex: Int32 = -1
    @Published var logs: [String] = []
    @Published var reconnectAttempt: Int = 0
    @Published var reconnectFailed: Bool = false
    @Published var errorMessage: String?
    @Published var micEnabled: Bool = false

    let media = StreamMediaPipeline()
    var metalView: AetherMetalVideoView { media.metalView }

    private let gamepadMonitor = HardwareGamepadMonitor()
    private let micController = MicPassthroughController()
    private var userStopped = false
    private var activeGen: UInt64 = 0
    private var currentRequest: StreamLaunchRequest?
    private var currentAuthToken: String = ""
    private var currentConfig = StreamConfig()
    private weak var appModel: AetherAppModel?

    @MainActor
    func start(request: StreamLaunchRequest, appModel: AetherAppModel) {
        self.appModel = appModel
        self.currentRequest = request
        self.currentAuthToken = appModel.authToken
        self.currentConfig = appModel.config
        self.userStopped = false
        self.activeDisplayIndex = currentConfig.useVdd ? -1 : 0

        media.start(keepAspect: currentConfig.aspectMode == .fit, muted: currentConfig.audioMuted) { [weak self] fps in
            self?.metrics.fps = fps
        }
        gamepadMonitor.start()
        UIApplication.shared.isIdleTimerDisabled = true
        launchSessionWorker()
    }

    func stop() {
        userStopped = true
        activeGen &+= 1
        aether_ios_stop_session()
        gamepadMonitor.stop()
        micController.stop()
        media.stop()
        UIApplication.shared.isIdleTimerDisabled = false
    }

    @MainActor
    func applyConfig(_ newConfig: StreamConfig) {
        let needsReconnect =
            newConfig.fps != currentConfig.fps ||
            newConfig.codecPref != currentConfig.codecPref ||
            newConfig.qualityPreset != currentConfig.qualityPreset ||
            newConfig.customBitrateMbps != currentConfig.customBitrateMbps ||
            newConfig.streamScale != currentConfig.streamScale ||
            newConfig.useVdd != currentConfig.useVdd ||
            newConfig.vddResolution != currentConfig.vddResolution

        currentConfig = newConfig
        appModel?.updateConfig(newConfig)
        media.updateDisplayOptions(keepAspect: newConfig.aspectMode == .fit, muted: newConfig.audioMuted)

        if needsReconnect {
            appendLog("Áp dụng cấu hình mới — đang kết nối lại…")
            activeGen &+= 1
            aether_ios_stop_session()
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { [weak self] in
                guard let self, !self.userStopped else { return }
                self.handshakeStage = 0
                self.reconnectFailed = false
                self.launchSessionWorker()
            }
        }
    }

    func switchHostDisplay(to target: Int32) {
        activeDisplayIndex = target
        aether_ios_switch_display(target)
        appendLog(target < 0 ? "Chuyển sang Màn hình ảo (VDD)" : "Chuyển sang màn hình #\(target)")
    }

    func toggleMic() {
        if micEnabled {
            micController.stop()
            micEnabled = false
            appendLog("Đã tắt micro")
        } else {
            micController.start { [weak self] ok in
                self?.micEnabled = ok
                self?.appendLog(ok ? "Đã bật micro truyền về PC" : "Không có quyền truy cập micro")
            }
        }
    }

    func requestKeyframe() {
        aether_ios_request_idr()
        appendLog("Đã yêu cầu khung hình khóa (IDR)")
    }

    func retryNow() {
        reconnectFailed = false
        reconnectAttempt = 0
        errorMessage = nil
        launchSessionWorker()
    }

    private func launchSessionWorker() {
        guard let req = currentRequest else { return }
        activeGen &+= 1
        let myGen = activeGen
        let cfg = currentConfig
        let token = currentAuthToken

        let screen = UIScreen.main.nativeBounds
        let capsJson = AetherFfiBridge.buildCapsJson(
            config: cfg,
            nativeWidth: Int(max(screen.width, screen.height)),
            nativeHeight: Int(min(screen.width, screen.height)),
            displayIndex: activeDisplayIndex
        )

        DispatchQueue.global(qos: .userInteractive).async { [weak self] in
            guard let self else { return }
            for attempt in 1...3 {
                if self.userStopped || self.activeGen != myGen { return }
                DispatchQueue.main.async {
                    self.handshakeStage = 0
                    self.reconnectAttempt = attempt > 1 ? attempt : 0
                }
                self.appendLog("Kết nối lần \(attempt)/3 tới \(req.hostName)…")
                let ok = self.runSingleAttempt(req: req, cfg: cfg, token: token, capsJson: capsJson)
                if ok || self.userStopped || self.activeGen != myGen { return }
                if attempt < 3 {
                    Thread.sleep(forTimeInterval: TimeInterval(attempt * 2))
                } else {
                    DispatchQueue.main.async {
                        self.reconnectFailed = true
                        self.errorMessage = "Không thể kết nối P2P tới \(req.hostName)."
                    }
                }
            }
        }
    }

    private func runSingleAttempt(req: StreamLaunchRequest, cfg: StreamConfig, token: String, capsJson: String) -> Bool {
        let retained = Unmanaged.passRetained(self)
        defer { retained.release() }
        var cbs = makeCallbacks(userData: retained.toOpaque())
        return req.directIp.withCString { dip in
            cfg.signalUrl.withCString { surl in
                cfg.stunAddr.withCString { stun in
                    token.withCString { tok in
                        req.targetDeviceId.withCString { tid in
                            req.inviteCode.withCString { inv in
                                capsJson.withCString { cjson in
                                    aether_ios_start_session(dip, surl, stun, tok, tid, inv, cjson, &cbs)
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    private func makeCallbacks(userData: UnsafeMutableRawPointer) -> AetherIosCallbacks {
        AetherIosCallbacks(
            user_data: userData,
            on_log: { u, msg in
                guard let u, let msg else { return }
                Unmanaged<StreamSessionController>.fromOpaque(u).takeUnretainedValue()
                    .appendLog(String(cString: msg))
            },
            on_lan_endpoint: { u, addr in
                guard let u, let addr else { return }
                let ctrl = Unmanaged<StreamSessionController>.fromOpaque(u).takeUnretainedValue()
                let s = String(cString: addr)
                DispatchQueue.main.async {
                    if let reqId = ctrl.currentRequest?.targetDeviceId, !reqId.isEmpty {
                        ctrl.appModel?.prefs.setCachedLanAddr(s, for: reqId)
                    }
                }
            },
            on_negotiated: { u, codecId, w, h, dispPtr in
                guard let u else { return }
                let ctrl = Unmanaged<StreamSessionController>.fromOpaque(u).takeUnretainedValue()
                ctrl.handleNegotiated(
                    codecId: codecId,
                    width: Int(w),
                    height: Int(h),
                    displaysJson: dispPtr.map { String(cString: $0) } ?? "[]"
                )
            },
            on_video_frame: { u, data, len in
                guard let u, let data, len > 0 else { return }
                Unmanaged<StreamSessionController>.fromOpaque(u).takeUnretainedValue()
                    .media.enqueueVideoFrame(Data(bytes: data, count: len))
            },
            on_audio_frame: { u, data, len, sr in
                guard let u, let data, len > 0 else { return }
                Unmanaged<StreamSessionController>.fromOpaque(u).takeUnretainedValue()
                    .media.enqueueAudioPacket(Data(bytes: data, count: len), sampleRate: sr)
            },
            on_rumble: { u, left, right in
                guard let u else { return }
                Unmanaged<StreamSessionController>.fromOpaque(u).takeUnretainedValue()
                    .media.triggerRumble(left: left, right: right)
            },
            on_metrics: { u, rtt, vid, jit, loss, kbps in
                guard let u else { return }
                let ctrl = Unmanaged<StreamSessionController>.fromOpaque(u).takeUnretainedValue()
                DispatchQueue.main.async {
                    ctrl.metrics.rttMs = rtt
                    ctrl.metrics.videoMs = vid
                    ctrl.metrics.jitterMs = jit
                    ctrl.metrics.lossPct = loss
                    ctrl.metrics.bitrateKbps = Int(kbps)
                }
            },
            on_stage: { u, st in
                guard let u else { return }
                let ctrl = Unmanaged<StreamSessionController>.fromOpaque(u).takeUnretainedValue()
                DispatchQueue.main.async {
                    if st < 4 { ctrl.handshakeStage = Int(st) }
                }
            }
        )
    }

    private func handleNegotiated(codecId: Int32, width: Int, height: Int, displaysJson: String) {
        media.configureCodec(codecId: codecId)
        let label = (codecId == 1) ? "HEVC" : (codecId == 0 ? "AV1" : "H.264")
        let displays = displaysJson.data(using: .utf8)
            .flatMap { try? JSONDecoder().decode([HostDisplayInfo].self, from: $0) } ?? []
        DispatchQueue.main.async {
            self.metrics.codecLabel = label
            self.metrics.width = width
            self.metrics.height = height
            self.hostDisplays = displays
        }
    }

    func appendLog(_ msg: String) {
        let df = DateFormatter()
        df.dateFormat = "HH:mm:ss"
        let line = "[\(df.string(from: Date()))] \(msg)"
        DispatchQueue.main.async {
            self.logs.append(line)
            if self.logs.count > 250 { self.logs.removeFirst(self.logs.count - 250) }
        }
    }
}
