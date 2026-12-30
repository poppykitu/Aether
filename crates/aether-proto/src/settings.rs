use serde::{Deserialize, Serialize};
use std::path::Path;

fn default_fps() -> u32 {
    120
}

fn default_codec() -> String {
    "auto".to_string()
}

fn default_resolution() -> String {
    "native".to_string()
}

fn default_quality_preset() -> String {
    "auto".to_string()
}

fn default_render_scale() -> String {
    "auto".to_string()
}

fn default_true() -> bool {
    true
}

/// Canonical streaming configuration shared across desktop UI, host, and clients.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamSettings {
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default = "default_codec")]
    pub codec: String,
    #[serde(default = "default_resolution")]
    pub resolution: String,
    #[serde(default = "default_quality_preset")]
    pub quality_preset: String,
    #[serde(default = "default_render_scale")]
    pub render_scale: String,
    #[serde(default = "default_true")]
    pub use_vdd: bool,
    #[serde(default = "default_true")]
    pub show_hud: bool,
    #[serde(default)]
    pub max_bitrate_kbps: Option<u32>,
    #[serde(default)]
    pub min_bitrate_kbps: Option<u32>,
    #[serde(default = "default_true")]
    pub audio_enabled: bool,
    #[serde(default)]
    pub mute_host_audio: bool,
    #[serde(default)]
    pub mic_render_device: String,
    #[serde(default)]
    pub output_index: u32,
    #[serde(default)]
    pub privacy_blank_monitors: bool,
    #[serde(default)]
    pub auto_tablet_mode: bool,
}

impl Default for StreamSettings {
    fn default() -> Self {
        Self {
            fps: default_fps(),
            codec: default_codec(),
            resolution: default_resolution(),
            quality_preset: default_quality_preset(),
            render_scale: default_render_scale(),
            use_vdd: true,
            show_hud: true,
            max_bitrate_kbps: None,
            min_bitrate_kbps: None,
            audio_enabled: true,
            mute_host_audio: false,
            mic_render_device: String::new(),
            output_index: 0,
            privacy_blank_monitors: false,
            auto_tablet_mode: false,
        }
    }
}

/// Network link measurement and adaptive bitrate recommendation shared across UI and host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkProbeResult {
    pub rtt_ms: u32,
    pub jitter_ms: u32,
    pub loss_pct: f32,
    pub is_lan: bool,
    pub grade: String,
    pub recommended_preset: String,
    pub recommended_bitrate_mbps: u32,
    pub recommended_scale: String,
    pub summary: String,
}

/// Computes a recommended quality preset, bitrate ceiling (Mbps), and render scale from measured
/// network link telemetry (`rtt_ms`, `jitter_ms`, `loss_pct`, optional `bandwidth_mbps`, `is_lan`).
pub fn recommend_bitrate_for_link(
    rtt_ms: u32,
    jitter_ms: u32,
    loss_pct: f32,
    bandwidth_mbps: Option<f32>,
    is_lan: bool,
) -> NetworkProbeResult {
    let bw = bandwidth_mbps.unwrap_or(if is_lan { 200.0 } else { 60.0 });
    let loss = loss_pct.clamp(0.0, 100.0);

    if loss >= 2.5 || rtt_ms > 75 || jitter_ms > 18 || bw < 15.0 {
        NetworkProbeResult {
            rtt_ms,
            jitter_ms,
            loss_pct: (loss * 10.0).round() / 10.0,
            is_lan,
            grade: "Yếu".to_string(),
            recommended_preset: "low".to_string(),
            recommended_bitrate_mbps: 8,
            recommended_scale: "50".to_string(),
            summary: "Đường truyền có độ trễ hoặc mất gói cao — ưu tiên chế độ Tiết kiệm (8 Mbps) và tỉ lệ 50% để giữ độ mượt.".to_string(),
        }
    } else if loss >= 0.8 || rtt_ms > 35 || jitter_ms > 8 || bw < 35.0 {
        NetworkProbeResult {
            rtt_ms,
            jitter_ms,
            loss_pct: (loss * 10.0).round() / 10.0,
            is_lan,
            grade: "Trung bình".to_string(),
            recommended_preset: "balanced".to_string(),
            recommended_bitrate_mbps: 20,
            recommended_scale: "75".to_string(),
            summary:
                "Đường truyền ổn định mức khá — phù hợp Cân bằng (20 Mbps) và tỉ lệ luồng 75%."
                    .to_string(),
        }
    } else if is_lan && rtt_ms <= 12 && jitter_ms <= 3 && loss < 0.2 && bw >= 100.0 {
        NetworkProbeResult {
            rtt_ms,
            jitter_ms,
            loss_pct: (loss * 10.0).round() / 10.0,
            is_lan,
            grade: "Xuất sắc".to_string(),
            recommended_preset: "ultra".to_string(),
            recommended_bitrate_mbps: 75,
            recommended_scale: "100".to_string(),
            summary: "Mạng LAN độ trễ cực thấp — sẵn sàng truyền phát Tối đa (75 Mbps) ở độ phân giải 100%.".to_string(),
        }
    } else {
        NetworkProbeResult {
            rtt_ms,
            jitter_ms,
            loss_pct: (loss * 10.0).round() / 10.0,
            is_lan,
            grade: "Tốt".to_string(),
            recommended_preset: "high".to_string(),
            recommended_bitrate_mbps: 40,
            recommended_scale: "100".to_string(),
            summary: "Đường truyền nhanh và ổn định — khuyến nghị Sắc nét (40 Mbps) ở tỉ lệ 100%."
                .to_string(),
        }
    }
}

/// Host runtime configuration serialized to JSON (`host-config.json`) by `aether-windows`
/// and read by `aether-host` at startup and on [`crate::HostCommand::ReloadConfig`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostConfig {
    #[serde(default = "default_true")]
    pub direct_lan_enabled: bool,
    #[serde(default)]
    pub lan_pin: Option<String>,
    #[serde(default)]
    pub trusted_devices: Vec<String>,
    #[serde(default)]
    pub blocked_devices: Vec<String>,
    #[serde(default = "default_true")]
    pub reject_when_busy: bool,
    #[serde(default)]
    pub stream_settings: StreamSettings,
}

impl Default for HostConfig {
    fn default() -> Self {
        Self {
            direct_lan_enabled: true,
            lan_pin: None,
            trusted_devices: Vec::new(),
            blocked_devices: Vec::new(),
            reject_when_busy: true,
            stream_settings: StreamSettings::default(),
        }
    }
}

impl HostConfig {
    /// Loads a [`HostConfig`] from a JSON file, returning `None` if missing or invalid.
    pub fn load_from_file(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&text).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_settings_backwards_compatible_with_minimal_json() {
        let legacy =
            r#"{"fps":60,"codec":"hevc","resolution":"1080p","use_vdd":false,"show_hud":true}"#;
        let parsed: StreamSettings = serde_json::from_str(legacy).unwrap();
        assert_eq!(parsed.fps, 60);
        assert_eq!(parsed.codec, "hevc");
        assert_eq!(parsed.resolution, "1080p");
        assert!(!parsed.use_vdd);
        assert!(parsed.show_hud);
        assert!(parsed.audio_enabled);
        assert!(!parsed.mute_host_audio);
        assert_eq!(parsed.output_index, 0);
        assert_eq!(parsed.max_bitrate_kbps, None);
        assert_eq!(parsed.quality_preset, "auto");
        assert_eq!(parsed.render_scale, "auto");
    }

    #[test]
    fn recommend_bitrate_tiers_match_link_conditions() {
        let lan = recommend_bitrate_for_link(3, 1, 0.0, Some(300.0), true);
        assert_eq!(lan.recommended_preset, "ultra");
        assert_eq!(lan.recommended_bitrate_mbps, 75);
        assert_eq!(lan.recommended_scale, "100");

        let good = recommend_bitrate_for_link(18, 4, 0.2, Some(80.0), false);
        assert_eq!(good.recommended_preset, "high");
        assert_eq!(good.recommended_bitrate_mbps, 40);

        let mid = recommend_bitrate_for_link(48, 12, 1.0, Some(30.0), false);
        assert_eq!(mid.recommended_preset, "balanced");
        assert_eq!(mid.recommended_bitrate_mbps, 20);
        assert_eq!(mid.recommended_scale, "75");

        let weak = recommend_bitrate_for_link(95, 25, 3.5, Some(10.0), false);
        assert_eq!(weak.recommended_preset, "low");
        assert_eq!(weak.recommended_bitrate_mbps, 8);
        assert_eq!(weak.recommended_scale, "50");
    }

    #[test]
    fn host_config_json_roundtrip() {
        let cfg = HostConfig {
            direct_lan_enabled: false,
            lan_pin: Some("482910".into()),
            trusted_devices: vec!["pixel-9".into()],
            blocked_devices: vec!["rogue-1".into()],
            reject_when_busy: true,
            stream_settings: StreamSettings {
                max_bitrate_kbps: Some(25_000),
                audio_enabled: false,
                output_index: 1,
                ..StreamSettings::default()
            },
        };
        let json = serde_json::to_string_pretty(&cfg).unwrap();
        let decoded: HostConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, cfg);
    }
}
