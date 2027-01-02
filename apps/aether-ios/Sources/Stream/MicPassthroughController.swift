import AVFoundation
import Foundation

final class MicPassthroughController {
    private let engine = AVAudioEngine()
    private var running = false

    func start(completion: @escaping (Bool) -> Void) {
        if running {
            completion(true)
            return
        }
        AVAudioSession.sharedInstance().requestRecordPermission { [weak self] granted in
            DispatchQueue.main.async {
                guard let self, granted else {
                    completion(false)
                    return
                }
                let ok = self.startCaptureEngine()
                completion(ok)
            }
        }
    }

    func stop() {
        guard running else { return }
        running = false
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
        try? AVAudioSession.sharedInstance().setCategory(
            .playback,
            options: [.mixWithOthers]
        )
    }

    private func startCaptureEngine() -> Bool {
        let session = AVAudioSession.sharedInstance()
        do {
            try session.setCategory(
                .playAndRecord,
                mode: .voiceChat,
                options: [.defaultToSpeaker, .allowBluetoothHFP, .mixWithOthers]
            )
            try session.setPreferredSampleRate(48_000)
            try session.setPreferredIOBufferDuration(0.01)
            try session.setActive(true)
        } catch {
            return false
        }

        let input = engine.inputNode
        let hwFmt = input.inputFormat(forBus: 0)
        guard hwFmt.sampleRate > 0, hwFmt.channelCount > 0 else { return false }

        let targetFmt = AVAudioFormat(
            commonFormat: .pcmFormatInt16,
            sampleRate: 48_000,
            channels: 1,
            interleaved: true
        )
        guard let targetFmt, let converter = AVAudioConverter(from: hwFmt, to: targetFmt) else {
            return false
        }

        input.removeTap(onBus: 0)
        input.installTap(onBus: 0, bufferSize: 960, format: hwFmt) { buffer, _ in
            let ratio = targetFmt.sampleRate / hwFmt.sampleRate
            let outCap = AVAudioFrameCount(max(480, Int(Double(buffer.frameLength) * ratio) + 64))
            guard let outBuf = AVAudioPCMBuffer(pcmFormat: targetFmt, frameCapacity: outCap) else {
                return
            }
            var consumed = false
            var err: NSError?
            let status = converter.convert(to: outBuf, error: &err) { _, outStatus in
                if consumed {
                    outStatus.pointee = .noDataNow
                    return nil
                }
                consumed = true
                outStatus.pointee = .haveData
                return buffer
            }
            guard status != .error, outBuf.frameLength > 0,
                  let chData = outBuf.int16ChannelData else { return }
            let byteCount = Int(outBuf.frameLength) * MemoryLayout<Int16>.size
            chData[0].withMemoryRebound(to: UInt8.self, capacity: byteCount) { ptr in
                aether_ios_send_mic_pcm(ptr, byteCount, 48_000, 1)
            }
        }

        do {
            try engine.start()
            running = true
            return true
        } catch {
            input.removeTap(onBus: 0)
            return false
        }
    }
}
