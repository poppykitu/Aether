use aether_client_core::ConnectTarget;
use aether_proto::{DecoderCapabilities, VideoCodec};
use std::sync::{atomic::AtomicBool, Arc};
use std::time::Duration;

/// Configuration for running an Aether streaming client session.
#[derive(Debug, Clone)]
pub struct ClientConfig {
    pub target: ConnectTarget,
    pub max_fps: u32,
    pub codec_pref: String,
    pub resolution: String,
    pub use_vdd: bool,
    pub lan_pin: Option<String>,
    pub window_title: String,
    pub auto_reconnect: bool,
    pub max_reconnect_attempts: u32,
    pub stop_flag: Option<Arc<AtomicBool>>,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            target: ConnectTarget::LanDiscover {
                timeout: Duration::from_secs(10),
            },
            max_fps: 120,
            codec_pref: "auto".into(),
            resolution: "native".into(),
            use_vdd: true,
            lan_pin: None,
            window_title: "Aether Stream".into(),
            auto_reconnect: true,
            max_reconnect_attempts: 3,
            stop_flag: None,
        }
    }
}

/// Builds `DecoderCapabilities` from hardware support and user stream preferences.
pub fn build_client_capabilities(
    hw_av1: bool,
    hw_hevc: bool,
    hw_h264: bool,
    screen_size: (u32, u32),
    cfg: &ClientConfig,
) -> DecoderCapabilities {
    let pref = cfg.codec_pref.trim().to_ascii_lowercase();
    let mut hw_codecs = Vec::new();
    match pref.as_str() {
        "av1" if hw_av1 => hw_codecs.push(VideoCodec::Av1),
        "hevc" | "h265" if hw_hevc => hw_codecs.push(VideoCodec::Hevc),
        "h264" if hw_h264 => hw_codecs.push(VideoCodec::H264),
        _ => {
            if hw_av1 {
                hw_codecs.push(VideoCodec::Av1);
            }
            if hw_hevc {
                hw_codecs.push(VideoCodec::Hevc);
            }
            if hw_h264 || hw_codecs.is_empty() {
                hw_codecs.push(VideoCodec::H264);
            }
        }
    }
    if hw_codecs.is_empty() {
        hw_codecs.push(VideoCodec::H264);
    }

    let (max_width, max_height) = match cfg.resolution.trim().to_ascii_lowercase().as_str() {
        "1440p" => (2560, 1440),
        "1080p" => (1920, 1080),
        "720p" => (1280, 720),
        _ => (screen_size.0.max(1280), screen_size.1.max(720)),
    };

    DecoderCapabilities {
        hw_codecs,
        supports_10bit: true,
        supports_hdr: false,
        supports_444: true,
        max_width,
        max_height,
        max_fps: cfg.max_fps.clamp(30, 240),
        use_vdd: cfg.use_vdd,
        max_bitrate_kbps: None,
        encode_scale_pct: None,
        display_index: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_caps_respects_codec_resolution_and_vdd() {
        let cfg = ClientConfig {
            max_fps: 90,
            codec_pref: "hevc".into(),
            resolution: "1080p".into(),
            use_vdd: false,
            ..Default::default()
        };
        let caps = build_client_capabilities(true, true, true, (2560, 1440), &cfg);
        assert_eq!(caps.hw_codecs, vec![VideoCodec::Hevc]);
        assert_eq!((caps.max_width, caps.max_height), (1920, 1080));
        assert_eq!(caps.max_fps, 90);
        assert!(!caps.use_vdd);
    }
}
