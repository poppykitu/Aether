use aether_proto::{StreamConfig, VideoCodec};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StreamStats {
    pub rtt_ms: f32,
    pub host_encode_ms: f32,
    pub client_decode_ms: f32,
    pub fps: f32,
    pub bitrate_kbps: u32,
    pub packet_loss_pct: f32,
    pub fec_recovered_packets: u64,
}

/// Platform hardware video decoder interface (D3D11VA / VideoToolbox / MediaCodec / VAAPI).
pub trait VideoDecoder: Send {
    fn init(&mut self, config: &StreamConfig) -> anyhow::Result<()>;
    fn decode_frame(&mut self, nal_unit: &[u8], pts_us: u64) -> anyhow::Result<()>;
    fn codec(&self) -> VideoCodec;
}
