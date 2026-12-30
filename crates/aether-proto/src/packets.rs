use bytes::{Buf, BufMut, Bytes, BytesMut};
use thiserror::Error;

#[path = "input_types.rs"]
mod input_types;
#[path = "stream_types.rs"]
mod stream_types;

pub use input_types::{ControlMessage, ControllerKind, GamepadState, InputEvent};
pub use stream_types::{
    negotiate_stream_config, recommended_max_bitrate_kbps, ChromaFormat, ClientPermissions,
    DecoderCapabilities, DisplayMode, FeedbackPacket, HostDisplayInfo, NegotiatedStreamConfig,
    StreamConfig, VideoCodec,
};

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

pub fn encode_packet(header: &PacketHeader, payload: &[u8]) -> Bytes {
    let mut buf = BytesMut::with_capacity(AETHER_HEADER_LEN + payload.len());
    header.encode(&mut buf);
    buf.put_slice(payload);
    buf.freeze()
}
