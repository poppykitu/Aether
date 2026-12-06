package app.aether.stream

import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build

data class HardwareCaps(
    val hasAv1: Boolean,
    val hasHevc: Boolean,
    val hasH264: Boolean,
    val supports10Bit: Boolean
)

/**
 * Probes MediaCodecList for true hardware video decoders only.
 * Explicitly excludes software decoders (c2.android.*, OMX.google.*, dav1d).
 */
object HardwareDecoderProbe {
    fun probe(): HardwareCaps {
        val list = MediaCodecList(MediaCodecList.REGULAR_CODECS)
        var av1 = false
        var hevc = false
        var h264 = false
        var tenBit = false

        for (info in list.codecInfos) {
            if (info.isEncoder) continue
            val name = info.name.lowercase()
            if (name.startsWith("c2.android.") || name.startsWith("omx.google.") || name.contains("dav1d")) {
                continue
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q && !info.isHardwareAccelerated) {
                continue
            }
            for (mime in info.supportedTypes) {
                when (mime.lowercase()) {
                    MediaFormat.MIMETYPE_VIDEO_AV1 -> {
                        av1 = true
                        tenBit = tenBit || supports10BitProfile(info, mime)
                    }
                    MediaFormat.MIMETYPE_VIDEO_HEVC -> {
                        hevc = true
                        tenBit = tenBit || supports10BitProfile(info, mime)
                    }
                    MediaFormat.MIMETYPE_VIDEO_AVC -> h264 = true
                }
            }
        }
        return HardwareCaps(av1, hevc, h264, tenBit)
    }

    private fun supports10BitProfile(info: MediaCodecInfo, mime: String): Boolean {
        val caps = info.getCapabilitiesForType(mime)
        return caps.profileLevels.any {
            it.profile == MediaCodecInfo.CodecProfileLevel.HEVCProfileMain10 ||
                it.profile == MediaCodecInfo.CodecProfileLevel.AV1ProfileMain10
        }
    }
}
