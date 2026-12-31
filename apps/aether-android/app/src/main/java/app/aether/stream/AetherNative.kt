package app.aether.stream

object AetherNative {
    val isLoaded: Boolean = try {
        System.loadLibrary("aether_android_jni")
        true
    } catch (_: UnsatisfiedLinkError) {
        false
    }

    external fun buildCapabilitiesJson(
        hasHwAv1: Boolean,
        hasHwHevc: Boolean,
        hasHwH264: Boolean,
        supports10Bit: Boolean,
        supportsHdr: Boolean,
        maxWidth: Int,
        maxHeight: Int,
        maxFps: Int,
        useVdd: Boolean,
        maxBitrateKbps: Int,
        encodeScalePct: Int = 100,
        privacyBlankMonitors: Int = -1,
        targetDisplayIndex: Int = -1
    ): String

    external fun nativeDiscoverDevices(
        signalWsUrl: String,
        googleToken: String
    ): String

    external fun nativeClaimPairQr(
        signalWsUrl: String,
        pairToken: String,
        deviceId: String,
        deviceName: String
    ): String

    external fun nativeApproveLoginQr(
        signalWsUrl: String,
        authToken: String,
        loginToken: String
    ): String

    external fun nativeStartSession(
        directHostIp: String,
        signalWsUrl: String,
        stunAddr: String,
        googleToken: String,
        targetDeviceId: String,
        inviteCode: String,
        capsJson: String,
        callback: FrameCallback
    ): Boolean

    external fun nativeSendMouseRel(dx: Int, dy: Int)
    external fun nativeSendMouseAbs(xNorm: Float, yNorm: Float)
    external fun nativeSendMouseBtn(button: Int, pressed: Boolean)
    external fun nativeSendMouseWheel(deltaX: Int, deltaY: Int)
    external fun nativeSendMicPcm(pcmData: ByteArray, sampleRate: Int, channels: Int)
    external fun nativeSendTouch(pointerId: Int, xNorm: Float, yNorm: Float, phase: Int)
    external fun nativeSendGamepad(
        buttons: Int,
        lt: Int,
        rt: Int,
        lx: Int,
        ly: Int,
        rx: Int,
        ry: Int
    )

    external fun nativeRequestIdr()
    external fun nativeSwitchDisplay(outputIndex: Int)
    external fun nativeSetPrivacyBlank(enabled: Boolean)
    external fun nativeSetDisplayEnabled(id: String, isVirtual: Boolean, enabled: Boolean)
    external fun nativeRefreshDisplays()
    external fun nativeStopSession()

    interface FrameCallback {
        fun onLog(msg: String)
        fun onNegotiated(codecId: Int, width: Int, height: Int)
        fun onVideoFrame(nalData: ByteArray)
        fun onAudioFrame(opusData: ByteArray, sampleRate: Int)
        fun onAudioPcmFrame(pcmData: ByteArray, sampleRate: Int) {}
        fun onRumble(largeMotor: Int, smallMotor: Int)
        fun onMetrics(rttMs: Float, jitterMs: Float, lossPct: Float, bitrateKbps: Int) {}
        fun onVideoLatency(videoMs: Float) {}
        fun onCursorShape(width: Int, height: Int, hotspotX: Int, hotspotY: Int, rgba: ByteArray) {}
        fun onDisplayList(displaysJson: String, activeIndex: Int, vddAttached: Boolean, monitorsBlanked: Boolean) {}
        fun onLanEndpoint(addr: String) {}
    }
}
