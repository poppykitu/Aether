package app.aether.stream

object AetherNative {
    init {
        System.loadLibrary("aether_android_jni")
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
        useVdd: Boolean
    ): String

    external fun nativeDiscoverDevices(
        signalWsUrl: String,
        googleToken: String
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
    external fun nativeStopSession()

    interface FrameCallback {
        fun onLog(msg: String)
        fun onNegotiated(codecId: Int, width: Int, height: Int)
        fun onVideoFrame(nalData: ByteArray)
    }
}
