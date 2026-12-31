use bitflags::bitflags;
use bytes::{Buf, BufMut, Bytes, BytesMut};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Exclusive 4-byte Aether wire magic ("AETH").
/// Any packet not starting with this magic is immediately dropped.
pub const AETHER_MAGIC: [u8; 4] = *b"AETH";
pub const AETHER_PROTOCOL_VERSION: u16 = 1;
pub const AETHER_HEADER_LEN: usize = 16;

#[derive(Debug, Error)]
pub enum ProtoError {
    #[error("invalid Aether magic bytes")]
    InvalidMagic,
    #[error("unsupported protocol version: {0}")]
    UnsupportedVersion(u16),
    #[error("packet truncated: expected at least {expected} bytes, got {actual}")]
    Truncated { expected: usize, actual: usize },
    #[error("unknown packet type: {0}")]
    UnknownPacketType(u8),
    #[error("encryption/decryption failed: {0}")]
    Crypto(String),
    #[error("FEC error: {0}")]
    Fec(String),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PacketType {
    HandshakeInit = 0x01,
    HandshakeResp = 0x02,
    HandshakeFin = 0x03,
    Disconnect = 0x04,
    VideoShard = 0x10,
    AudioFrame = 0x20,
    MicFrame = 0x21,
    InputState = 0x30,
    RumbleFeedback = 0x31,
    CursorShape = 0x32,
    ControlReliable = 0x40,
    ControlAck = 0x41,
    Ping = 0x50,
    Pong = 0x51,
    Feedback = 0x52,
    Nack = 0x60,
}

impl TryFrom<u8> for PacketType {
    type Error = ProtoError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0x01 => Ok(Self::HandshakeInit),
            0x02 => Ok(Self::HandshakeResp),
            0x03 => Ok(Self::HandshakeFin),
            0x04 => Ok(Self::Disconnect),
            0x10 => Ok(Self::VideoShard),
            0x20 => Ok(Self::AudioFrame),
            0x21 => Ok(Self::MicFrame),
            0x30 => Ok(Self::InputState),
            0x31 => Ok(Self::RumbleFeedback),
            0x32 => Ok(Self::CursorShape),
            0x40 => Ok(Self::ControlReliable),
            0x41 => Ok(Self::ControlAck),
            0x50 => Ok(Self::Ping),
            0x51 => Ok(Self::Pong),
            0x52 => Ok(Self::Feedback),
            0x60 => Ok(Self::Nack),
            other => Err(ProtoError::UnknownPacketType(other)),
        }
    }
}

/// 16-byte common header for all Aether UDP datagrams.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PacketHeader {
    pub magic: [u8; 4],
    pub version: u16,
    pub packet_type: PacketType,
    pub flags: u8,
    pub session_id: u32,
    pub sequence: u32,
}

impl PacketHeader {
    pub fn new(packet_type: PacketType, session_id: u32, sequence: u32) -> Self {
        Self {
            magic: AETHER_MAGIC,
            version: AETHER_PROTOCOL_VERSION,
            packet_type,
            flags: 0,
            session_id,
            sequence,
        }
    }

    pub fn encode(&self, buf: &mut BytesMut) {
        buf.put_slice(&self.magic);
        buf.put_u16(self.version);
        buf.put_u8(self.packet_type as u8);
        buf.put_u8(self.flags);
        buf.put_u32(self.session_id);
        buf.put_u32(self.sequence);
    }

    pub fn decode(mut buf: &[u8]) -> Result<(Self, &[u8]), ProtoError> {
        if buf.len() < AETHER_HEADER_LEN {
            return Err(ProtoError::Truncated {
                expected: AETHER_HEADER_LEN,
                actual: buf.len(),
            });
        }
        let mut magic = [0u8; 4];
        buf.copy_to_slice(&mut magic);
        if magic != AETHER_MAGIC {
            return Err(ProtoError::InvalidMagic);
        }
        let version = buf.get_u16();
        if version != AETHER_PROTOCOL_VERSION {
            return Err(ProtoError::UnsupportedVersion(version));
        }
        let packet_type = PacketType::try_from(buf.get_u8())?;
        let flags = buf.get_u8();
        let session_id = buf.get_u32();
        let sequence = buf.get_u32();
        Ok((
            Self {
                magic,
                version,
                packet_type,
                flags,
                session_id,
                sequence,
            },
            buf,
        ))
    }
}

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
    /// Optional client override for privacy blanking physical monitors while VDD is active.
    #[serde(default)]
    pub privacy_blank_monitors: Option<bool>,
    /// Optional preferred DXGI output index `(adapter_idx << 16) | out_idx` when `use_vdd` is false.
    #[serde(default)]
    pub target_display_index: Option<u32>,
}

/// Metadata describing an active Windows display output available for capture.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DisplayInfo {
    /// Packed DXGI index `(adapter_idx << 16) | out_idx`.
    pub index: u32,
    /// Stable topology key (`<adapterLow>_<adapterHigh>_<targetId>`) or `"vdd"`.
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub left: i32,
    pub top: i32,
    pub is_primary: bool,
    pub is_virtual: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ControllerKind {
    Xbox360,
    DualShock4,
    /// Phase 2 native Xbox Series X|S GIP controller
    XboxSeriesXS,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GamepadState {
    pub player_index: u8,
    pub kind: ControllerKind,
    pub buttons: u32,
    pub left_trigger: u16,
    pub right_trigger: u16,
    pub thumb_lx: i16,
    pub thumb_ly: i16,
    pub thumb_rx: i16,
    pub thumb_ry: i16,
    pub share_pressed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum InputEvent {
    MouseMoveRelative {
        dx: i32,
        dy: i32,
    },
    MouseMoveAbsolute {
        x_norm: u16,
        y_norm: u16,
    },
    MouseButton {
        button: u8,
        pressed: bool,
    },
    MouseWheel {
        delta_x: i16,
        delta_y: i16,
    },
    KeyScancode {
        scancode: u16,
        extended: bool,
        pressed: bool,
    },
    Gamepad(GamepadState),
    /// Windows Touch Injection (phase: 0=Down, 1=Move, 2=Up, 3=Cancel)
    Touch {
        pointer_id: u32,
        x_norm: u16,
        y_norm: u16,
        phase: u8,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ControlMessage {
    SessionNegotiate(StreamConfig),
    SessionAccepted {
        permissions: ClientPermissions,
        active_display_id: u32,
    },
    LaunchApp {
        app_id: String,
    },
    ClipboardText {
        text: String,
    },
    ClipboardImage {
        mime: String,
        png_bytes: Vec<u8>,
    },
    FileOffer {
        transfer_id: u64,
        filename: String,
        size_bytes: u64,
    },
    FileChunk {
        transfer_id: u64,
        offset: u64,
        data: Vec<u8>,
    },
    RequestKeyframe,
    /// Client requests the Host's current list of active displays.
    ListDisplays,
    /// Host sends its active displays and currently captured output index.
    DisplayList {
        displays: Vec<DisplayInfo>,
        active_index: u32,
        vdd_attached: bool,
        monitors_blanked: bool,
    },
    /// Client switches the live capture stream to a specific DXGI output index.
    SwitchDisplay {
        output_index: u32,
    },
    /// Client toggles privacy blanking of physical monitors while VDD is active.
    SetPrivacyBlank {
        enabled: bool,
    },
    /// Client enables or disables an individual display (physical monitor or VDD).
    SetDisplayEnabled {
        id: String,
        is_virtual: bool,
        enabled: bool,
    },
}

pub fn encode_packet(header: &PacketHeader, payload: &[u8]) -> Bytes {
    let mut buf = BytesMut::with_capacity(AETHER_HEADER_LEN + payload.len());
    header.encode(&mut buf);
    buf.put_slice(payload);
    buf.freeze()
}
