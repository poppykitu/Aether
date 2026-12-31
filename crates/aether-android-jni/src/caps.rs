use aether_proto::{DecoderCapabilities, VideoCodec};
use jni::objects::JClass;
use jni::sys::{jboolean, jint, jstring};
use jni::JNIEnv;

/// Parses hardware-only codec list from Android `MediaCodecList` (excluding `c2.android.*`)
/// and serializes `DecoderCapabilities` JSON for the `Noise_XX` handshake.
#[allow(clippy::too_many_arguments)]
pub fn build_android_caps_json(
    has_hw_av1: bool,
    has_hw_hevc: bool,
    has_hw_h264: bool,
    supports_10bit: bool,
    supports_hdr: bool,
    max_width: u32,
    max_height: u32,
    max_fps: u32,
    use_vdd: bool,
    max_bitrate_kbps: u32,
    encode_scale_pct: u32,
    privacy_blank_monitors: Option<bool>,
    target_display_index: Option<u32>,
) -> String {
    let mut hw_codecs = Vec::new();
    if has_hw_av1 {
        hw_codecs.push(VideoCodec::Av1);
    }
    if has_hw_hevc {
        hw_codecs.push(VideoCodec::Hevc);
    }
    if has_hw_h264 || hw_codecs.is_empty() {
        hw_codecs.push(VideoCodec::H264);
    }
    let caps = DecoderCapabilities {
        hw_codecs,
        supports_10bit,
        supports_hdr,
        supports_444: false,
        max_width,
        max_height,
        max_fps,
        use_vdd,
        max_bitrate_kbps: if max_bitrate_kbps > 0 {
            Some(max_bitrate_kbps.clamp(2_000, 150_000))
        } else {
            None
        },
        encode_scale_pct: Some(encode_scale_pct.clamp(50, 100)),
        privacy_blank_monitors,
        target_display_index,
    };
    serde_json::to_string(&caps).unwrap_or_default()
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_buildCapabilitiesJson<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    has_hw_av1: jboolean,
    has_hw_hevc: jboolean,
    has_hw_h264: jboolean,
    supports_10bit: jboolean,
    supports_hdr: jboolean,
    max_width: jint,
    max_height: jint,
    max_fps: jint,
    use_vdd: jboolean,
    max_bitrate_kbps: jint,
    encode_scale_pct: jint,
    privacy_blank_monitors: jint,
    target_display_index: jint,
) -> jstring {
    let privacy_opt = match privacy_blank_monitors {
        0 => Some(false),
        1 => Some(true),
        _ => None, // -1 = inherit host setting
    };
    let target_display_opt = if target_display_index >= 0 {
        Some(target_display_index as u32)
    } else {
        None
    };
    let json = build_android_caps_json(
        has_hw_av1 != 0,
        has_hw_hevc != 0,
        has_hw_h264 != 0,
        supports_10bit != 0,
        supports_hdr != 0,
        max_width.max(640) as u32,
        max_height.max(480) as u32,
        max_fps.max(30) as u32,
        use_vdd != 0,
        max_bitrate_kbps.max(0) as u32,
        encode_scale_pct.clamp(50, 100) as u32,
        privacy_opt,
        target_display_opt,
    );
    env.new_string(json).expect("alloc jstring").into_raw()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_caps_never_requests_444() {
        let json = build_android_caps_json(
            true,
            true,
            true,
            true,
            true,
            2400,
            1080,
            120,
            true,
            30_000,
            50,
            Some(true),
            Some(1),
        );
        let caps: DecoderCapabilities = serde_json::from_str(&json).unwrap();
        assert!(!caps.supports_444);
        assert!(caps.use_vdd);
        assert_eq!(caps.max_bitrate_kbps, Some(30_000));
        assert_eq!(caps.encode_scale_pct, Some(50));
        assert_eq!(caps.privacy_blank_monitors, Some(true));
        assert_eq!(caps.target_display_index, Some(1));
        assert_eq!(caps.hw_codecs[0], VideoCodec::Av1);
    }
}
