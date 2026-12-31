package app.aether.stream.data

object AetherDefaults {
    const val SIGNAL_URL = "https://bwfoyyxgiqpsdjkfniml.supabase.co"
    const val STUN_ADDR = "stun.l.google.com:19302"
    const val DEV_TOKEN = "dev:owner"
}

data class HostDevice(
    val deviceId: String,
    val deviceName: String,
    val ownerSub: String = "",
    val isHost: Boolean = true
)

data class PairUriPayload(
    val signalUrl: String,
    val stunAddr: String,
    val pairToken: String,
    val hostId: String,
    val hostName: String
)

data class LoginQrPayload(
    val signalUrl: String,
    val stunAddr: String,
    val loginToken: String,
    val deviceId: String,
    val deviceName: String
)

sealed interface QrPayload {
    data class Pair(val payload: PairUriPayload) : QrPayload
    data class Login(val payload: LoginQrPayload) : QrPayload
}

data class PairClaimResult(
    val deviceToken: String,
    val userSub: String,
    val hostDeviceId: String,
    val devices: List<HostDevice>
)

enum class CodecPref(val index: Int, val label: String) {
    AUTO(0, "Tự động"),
    HEVC(1, "HEVC"),
    H264(2, "H.264"),
    AV1(3, "AV1");

    companion object {
        fun fromIndex(index: Int): CodecPref =
            entries.firstOrNull { it.index == index } ?: AUTO
    }
}

enum class VddResolution(val index: Int, val label: String) {
    NATIVE(0, "Theo máy"),
    QHD(1, "1440p"),
    FHD(2, "1080p"),
    HD(3, "720p");

    companion object {
        fun fromIndex(index: Int): VddResolution =
            entries.firstOrNull { it.index == index } ?: NATIVE
    }
}

enum class QualityPreset(
    val key: String,
    val label: String,
    val targetMbps: Int?,
    val description: String
) {
    AUTO("auto", "Tự động", null, "Tự cân chỉnh băng thông theo tình trạng đường truyền và hạn chế giật lag."),
    LOW("low", "Tiết kiệm", 8, "Giới hạn ~8 Mbps, ưu tiên độ mượt khi dùng 4G/5G hoặc Wi-Fi yếu."),
    BALANCED("balanced", "Cân bằng", 20, "Cân bằng giữa độ nét và độ trễ (~20 Mbps), phù hợp hằng ngày."),
    HIGH("high", "Sắc nét", 45, "Giữ chi tiết cao (~45 Mbps) trên mạng Wi-Fi 5/6 ổn định."),
    CUSTOM("custom", "Nâng cao", null, "Tự thiết lập giới hạn băng thông tối đa thủ công từ 5 đến 120 Mbps.");

    companion object {
        fun fromKey(key: String?): QualityPreset =
            entries.firstOrNull { it.key == key } ?: AUTO
    }
}

enum class StreamScale(val key: String, val label: String, val percent: Int) {
    AUTO("auto", "Tự động", 50),
    P100("100", "100%", 100),
    P75("75", "75%", 75),
    P50("50", "50%", 50);

    companion object {
        fun fromKey(key: String?): StreamScale =
            entries.firstOrNull { it.key == key } ?: AUTO
    }
}

data class NetworkProbeResult(
    val rttMs: Int,
    val jitterMs: Int,
    val lossPct: Float,
    val networkType: String,
    val grade: String,
    val recommendedPreset: QualityPreset,
    val recommendedBitrateMbps: Int,
    val recommendedScale: StreamScale,
    val summary: String
)

data class HostDisplayInfo(
    val index: Int,
    val id: String = "",
    val name: String,
    val width: Int,
    val height: Int,
    val left: Int = 0,
    val top: Int = 0,
    val isPrimary: Boolean = false,
    val isVirtual: Boolean = false,
    val enabled: Boolean = true
)

data class StreamConfig(
    val fps: Int = 120,
    val codecPref: CodecPref = CodecPref.AUTO,
    val qualityPreset: QualityPreset = QualityPreset.AUTO,
    val customBitrateMbps: Int = 35,
    val useVdd: Boolean = true,
    val targetDisplayIndex: Int = -1,
    val privacyBlankMonitors: Boolean = false,
    val vddResolution: VddResolution = VddResolution.NATIVE,
    val vddScalePct: Int = 100,
    val streamScale: StreamScale = StreamScale.AUTO,
    val showGamepad: Boolean = true,
    val showHud: Boolean = false,
    val hudShowFps: Boolean = true,
    val hudShowNetMs: Boolean = true,
    val hudShowVideoMs: Boolean = true,
    val hudShowLoss: Boolean = true,
    val hudShowBitrate: Boolean = false,
    val hudShowJitter: Boolean = false,
    val hudShowCodec: Boolean = true,
    val hudShowMiniChart: Boolean = false,
    val hudCollapsed: Boolean = false,
    val trackpadSensitivity: Float = 1.2f,
    val trackpadLocalCursor: Boolean = true,
    val directIp: String = "",
    val signalUrl: String = AetherDefaults.SIGNAL_URL,
    val stunAddr: String = AetherDefaults.STUN_ADDR
) {
    fun effectiveMaxBitrateKbps(): Int {
        return when (qualityPreset) {
            QualityPreset.AUTO -> 0
            QualityPreset.CUSTOM -> customBitrateMbps.coerceIn(5, 120) * 1000
            else -> (qualityPreset.targetMbps ?: 20) * 1000
        }
    }
}
