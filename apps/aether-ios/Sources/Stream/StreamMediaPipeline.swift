import CoreHaptics
import Foundation

final class StreamMediaPipeline {
    let metalView = AetherMetalVideoView(frame: .zero)

    private let decodeQueue = DispatchQueue(label: "app.aether.ios.decode", qos: .userInteractive)
    private let audioQueue = DispatchQueue(label: "app.aether.ios.audio", qos: .userInteractive)
    private let audioEngine = AetherOpusAudioEngine(sampleRate: 48_000, channels: 2)
    private var decoder: AetherVideoDecoder?
    private var hapticEngine: CHHapticEngine?

    private let frameLock = NSLock()
    private var pendingFrames: Int = 0
    private var decodedFramesCounter: Int = 0
    private var fpsTimer: Timer?

    func start(keepAspect: Bool, muted: Bool, onFps: @escaping (Int) -> Void) {
        metalView.keepAspect = keepAspect
        audioEngine.muted = muted
        _ = audioEngine.start()
        prepareHaptics()

        fpsTimer?.invalidate()
        fpsTimer = Timer.scheduledTimer(withTimeInterval: 1.0, repeats: true) { [weak self] _ in
            guard let self else { return }
            self.frameLock.lock()
            let count = self.decodedFramesCounter
            self.decodedFramesCounter = 0
            self.frameLock.unlock()
            onFps(count)
        }
    }

    func stop() {
        fpsTimer?.invalidate()
        fpsTimer = nil
        audioEngine.stop()
        decodeQueue.async { [weak self] in
            self?.decoder?.invalidate()
            self?.decoder = nil
        }
    }

    func updateDisplayOptions(keepAspect: Bool, muted: Bool) {
        metalView.keepAspect = keepAspect
        audioEngine.muted = muted
    }

    func configureCodec(codecId: Int32) {
        let codec: AetherIosCodec = (codecId == 1) ? .HEVC : .H264
        decodeQueue.async { [weak self] in
            guard let self else { return }
            if let dec = self.decoder {
                dec.resetCodec(codec)
            } else {
                self.decoder = AetherVideoDecoder(codec: codec)
            }
        }
    }

    func enqueueVideoFrame(_ data: Data) {
        frameLock.lock()
        if pendingFrames >= 2 {
            frameLock.unlock()
            return
        }
        pendingFrames += 1
        frameLock.unlock()

        decodeQueue.async { [weak self] in
            guard let self else { return }
            defer {
                self.frameLock.lock()
                self.pendingFrames = max(0, self.pendingFrames - 1)
                self.frameLock.unlock()
            }
            guard let dec = self.decoder else { return }
            data.withUnsafeBytes { raw in
                guard let base = raw.bindMemory(to: UInt8.self).baseAddress else { return }
                _ = dec.decodeAnnexB(base, length: UInt(data.count)) { [weak self] pb in
                    guard let self else { return }
                    if aether_ios_metal_present_pb(self.metalView, pb) {
                        self.frameLock.lock()
                        self.decodedFramesCounter += 1
                        self.frameLock.unlock()
                    }
                }
            }
        }
    }

    func enqueueAudioPacket(_ data: Data, sampleRate: Int32) {
        let sr = UInt32(max(8000, sampleRate))
        audioQueue.async { [weak self] in
            guard let self else { return }
            data.withUnsafeBytes { raw in
                if let base = raw.bindMemory(to: UInt8.self).baseAddress {
                    _ = self.audioEngine.enqueueOpusPacket(base, length: UInt(data.count), sampleRate: sr)
                }
            }
        }
    }

    func triggerRumble(left: Int32, right: Int32) {
        let strength = Float(max(left, right)) / 255.0
        guard strength > 0.08, let engine = hapticEngine else { return }
        let intensity = CHHapticEventParameter(parameterID: .hapticIntensity, value: min(1.0, strength))
        let sharpness = CHHapticEventParameter(parameterID: .hapticSharpness, value: 0.4)
        let ev = CHHapticEvent(eventType: .hapticTransient, parameters: [intensity, sharpness], relativeTime: 0)
        if let pat = try? CHHapticPattern(events: [ev], parameters: []),
           let player = try? engine.makePlayer(with: pat) {
            try? player.start(atTime: 0)
        }
    }

    private func prepareHaptics() {
        guard CHHapticEngine.capabilitiesForHardware().supportsHaptics else { return }
        hapticEngine = try? CHHapticEngine()
        try? hapticEngine?.start()
    }
}
