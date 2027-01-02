use bitflags::bitflags;
use serde::{Deserialize, Serialize};

bitflags! {
    /// Apollo-inspired per-client permissions enforced by Aether Host.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub struct ClientPermissions: u32 {
        const VIEW_STREAM   = 1 << 0;
        const MOUSE_INPUT   = 1 << 1;
        const KEYBOARD_INPUT= 1 << 2;
        const GAMEPAD_INPUT = 1 << 3;
        const CLIPBOARD     = 1 << 4;
        const FILE_TRANSFER = 1 << 5;
        const MIC_PASSTHRU  = 1 << 6;
        const LAUNCH_APPS   = 1 << 7;
        const OWNER_FULL    = 0xFF;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VideoCodec {
    Av1,
    Hevc,
    H264,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChromaFormat {
    Yuv420,
    /// Desktop-only (Windows -> Windows) for crisp text rendering
    Yuv444,
}

fn default_true() -> bool {
    true
}

/// Describes a physical monitor attached to the Host (DXGI output).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostDisplayInfo {
    /// Packed `(adapter_idx << 16) | output_idx` matching `DxgiCapture::new`.
    pub output_index: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub is_primary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecoderCapabilities {
    /// Hardware-only decoders (software decoders like dav1d must be excluded on Android)
    pub hw_codecs: Vec<VideoCodec>,
    pub supports_10bit: bool,
    pub supports_hdr: bool,
    pub supports_444: bool,
    pub max_width: u32,
    pub max_height: u32,
    pub max_fps: u32,
    #[serde(default = "default_true")]
    pub use_vdd: bool,
    #[serde(default)]
    pub max_bitrate_kbps: Option<u32>,
    /// Optional encode downscale percentage (50..=100). Windows VDD stays at full
    /// `max_width x max_height` for crisp native DPI/layout while the GPU downscales
    /// the encoded video stream to save bandwidth.
    #[serde(default)]
    pub encode_scale_pct: Option<u32>,
    /// Optional physical monitor index `(adapter_idx << 16) | output_idx` when `use_vdd == false`.
    #[serde(default)]
    pub display_index: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NegotiatedStreamConfig {
    pub codec: VideoCodec,
    pub chroma: ChromaFormat,
    pub bit_depth: u8,
    pub hdr: bool,
    pub intra_refresh: bool,
    pub rfi_enabled: bool,
    pub initial_bitrate_kbps: u32,
    pub max_bitrate_kbps: u32,
    /// Physical monitors reported by the Host during handshake (backward-compatible empty default).
    #[serde(default)]
    pub available_displays: Vec<HostDisplayInfo>,
    /// True when the Host understands in-session `DisplaySwitchCmd` packets inside `Feedback`.
    /// Defaults to `false` so older Hosts safely fall back to renegotiation.
    #[serde(default)]
    pub supports_hot_display_switch: bool,
}

/// Computes a balanced maximum bitrate budget (kbps) for the given codec, resolution, and FPS.
/// Baseline (1920x1080@60): AV1 = 8,000 kbps, HEVC = 10,500 kbps, H.264 = 14,000 kbps.
pub fn recommended_max_bitrate_kbps(codec: VideoCodec, width: u32, height: u32, fps: u32) -> u32 {
    let base_kbps: f64 = match codec {
        VideoCodec::Av1 => 8_000.0,
        VideoCodec::Hevc => 10_500.0,
        VideoCodec::H264 => 14_000.0,
    };
    let pixels_per_sec =
        (width.max(640) as f64) * (height.max(360) as f64) * (fps.clamp(30, 240) as f64);
    let baseline_pps = 1920.0 * 1080.0 * 60.0;
    let scale = (pixels_per_sec / baseline_pps).powf(0.75).clamp(0.5, 4.0);
    let raw = (base_kbps * scale).round() as u32;
    ((raw + 250) / 500 * 500).clamp(3_000, 45_000)
}

/// 3-tier hardware codec auto-negotiation: AV1 -> HEVC (10-bit / optional 4:4:4) -> H.264.
pub fn negotiate_stream_config(
    client_caps: &DecoderCapabilities,
    host_hw_codecs: &[VideoCodec],
    host_supports_444: bool,
    prefer_444_desktop: bool,
    max_bitrate_kbps: u32,
) -> NegotiatedStreamConfig {
    let codec = [VideoCodec::Av1, VideoCodec::Hevc, VideoCodec::H264]
        .into_iter()
        .find(|c| client_caps.hw_codecs.contains(c) && host_hw_codecs.contains(c))
        .unwrap_or(VideoCodec::H264);

    let chroma = if prefer_444_desktop
        && codec == VideoCodec::Hevc
        && client_caps.supports_444
        && host_supports_444
    {
        ChromaFormat::Yuv444
    } else {
        ChromaFormat::Yuv420
    };

    let bit_depth = if codec != VideoCodec::H264 && client_caps.supports_10bit {
        10
    } else {
        8
    };

    NegotiatedStreamConfig {
        codec,
        chroma,
        bit_depth,
        hdr: bit_depth == 10 && client_caps.supports_hdr,
        intra_refresh: true,
        rfi_enabled: true,
        initial_bitrate_kbps: (max_bitrate_kbps * 45 / 100)
            .max(2_500)
            .min(max_bitrate_kbps),
        max_bitrate_kbps,
        available_displays: Vec::new(),
        supports_hot_display_switch: false,
    }
}

/// Periodic client feedback (every 50-100ms) for ABR congestion control & RFI.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct FeedbackPacket {
    pub rtt_us: u32,
    pub jitter_us: u32,
    /// Packet loss in parts-per-million (e.g. 50_000 = 5.0%)
    pub loss_rate_ppm: u32,
    pub last_good_frame_id: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DisplayMode {
    /// Create a virtual display matching client dimensions & refresh rate, optionally hiding physical monitors.
    VirtualDisplay { hide_physical: bool },
    /// Mirror or capture an existing physical display.
    PhysicalDisplay { display_index: u32 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamConfig {
    pub width: u32,
    pub height: u32,
    pub refresh_num: u32,
    pub refresh_den: u32,
    pub hdr: bool,
    pub codec: VideoCodec,
    pub target_bitrate_kbps: u32,
    pub fec_data_shards: u8,
    pub fec_parity_shards: u8,
    pub display_mode: DisplayMode,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiated_config_defaults_hot_switch_false_for_legacy_host() {
        let legacy_json = r#"{
            "codec": "Hevc",
            "chroma": "Yuv420",
            "bit_depth": 10,
            "hdr": false,
            "intra_refresh": true,
            "rfi_enabled": true,
            "initial_bitrate_kbps": 10000,
            "max_bitrate_kbps": 20000,
            "available_displays": [{"output_index": 0, "name": "\\\\.\\DISPLAY1", "width": 2560, "height": 1440, "is_primary": true}]
        }"#;
        let parsed: NegotiatedStreamConfig = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(parsed.available_displays.len(), 1);
        assert!(!parsed.supports_hot_display_switch);
    }

    #[test]
    fn negotiated_config_preserves_hot_switch_true() {
        let modern_json = r#"{
            "codec": "Hevc",
            "chroma": "Yuv420",
            "bit_depth": 10,
            "hdr": false,
            "intra_refresh": true,
            "rfi_enabled": true,
            "initial_bitrate_kbps": 10000,
            "max_bitrate_kbps": 20000,
            "available_displays": [],
            "supports_hot_display_switch": true
        }"#;
        let parsed: NegotiatedStreamConfig = serde_json::from_str(modern_json).unwrap();
        assert!(parsed.supports_hot_display_switch);
    }
}
