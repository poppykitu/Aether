use crate::string_to_cstr;
use aether_proto::{DecoderCapabilities, VideoCodec};
use std::os::raw::c_char;

/// Serializes iOS VideoToolbox `DecoderCapabilities` JSON for the `Noise_XX` handshake.
#[allow(clippy::too_many_arguments)]
pub fn build_ios_caps_json(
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
    display_index: i32,
) -> String {
    let mut hw_codecs = Vec::new();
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
        max_width: max_width.clamp(640, 3840),
        max_height: max_height.clamp(480, 2160),
        max_fps: max_fps.clamp(30, 120),
        use_vdd,
        max_bitrate_kbps: if max_bitrate_kbps > 0 {
            Some(max_bitrate_kbps.clamp(2_000, 150_000))
        } else {
            None
        },
        encode_scale_pct: Some(encode_scale_pct.clamp(50, 100)),
        display_index: if !use_vdd && display_index >= 0 {
            Some(display_index as u32)
        } else {
            None
        },
    };
    serde_json::to_string(&caps).unwrap_or_default()
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn aether_ios_build_caps_json(
    has_hw_hevc: bool,
    has_hw_h264: bool,
    supports_10bit: bool,
    supports_hdr: bool,
    max_width: i32,
    max_height: i32,
    max_fps: i32,
    use_vdd: bool,
    max_bitrate_kbps: i32,
    encode_scale_pct: i32,
    display_index: i32,
) -> *mut c_char {
    let json = build_ios_caps_json(
        has_hw_hevc,
        has_hw_h264,
        supports_10bit,
        supports_hdr,
        max_width.max(640) as u32,
        max_height.max(480) as u32,
        max_fps.max(30) as u32,
        use_vdd,
        max_bitrate_kbps.max(0) as u32,
        encode_scale_pct.clamp(50, 100) as u32,
        display_index,
    );
    string_to_cstr(json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ios_caps_prefers_hevc_and_clamps_bounds() {
        let json = build_ios_caps_json(
            true, true, false, false, 2556, 1179, 120, true, 30_000, 75, -1,
        );
        let caps: DecoderCapabilities = serde_json::from_str(&json).unwrap();
        assert!(!caps.supports_444);
        assert!(caps.use_vdd);
        assert_eq!(caps.hw_codecs, vec![VideoCodec::Hevc, VideoCodec::H264]);
        assert_eq!(caps.max_bitrate_kbps, Some(30_000));
        assert_eq!(caps.encode_scale_pct, Some(75));
        assert_eq!(caps.display_index, None);
    }

    #[test]
    fn ios_caps_sets_physical_display_when_vdd_disabled() {
        let json = build_ios_caps_json(
            false, true, false, false, 1920, 1080, 60, false, 0, 100, 2,
        );
        let caps: DecoderCapabilities = serde_json::from_str(&json).unwrap();
        assert!(!caps.use_vdd);
        assert_eq!(caps.hw_codecs, vec![VideoCodec::H264]);
        assert_eq!(caps.display_index, Some(2));
        assert_eq!(caps.max_bitrate_kbps, None);
    }
}
