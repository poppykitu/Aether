use aether_proto::{
    encode_packet, AetherKeypair, DecoderCapabilities, HandshakeSession, InputEvent,
    NegotiatedStreamConfig, PacketHeader, PacketType, TransportCipher,
};
use bytes::Bytes;
use serde::Serialize;
use std::net::SocketAddr;
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;

pub struct ClientHandshakeParams<'a> {
    pub host_addr: SocketAddr,
    pub session_id: u32,
    pub client_kp: &'a AetherKeypair,
    pub caps: &'a DecoderCapabilities,
    pub ready_tag: &'a [u8],
    pub expected_remote_pubkey: Option<&'a [u8]>,
}

/// Deterministic 8-hex-char public key fingerprint (FNV-1a 64 upper 32 bits) for safe logs.
pub(crate) fn short_key_id(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{:08x}", (hash >> 32) as u32)
}

/// Executes the 3-message `Noise_XX` initiator handshake over UDP with retry and optional
/// static public key pinning against the signaling-provided host public key.
pub async fn perform_client_handshake(
    sock: &UdpSocket,
    params: ClientHandshakeParams<'_>,
    should_abort: impl Fn() -> bool,
) -> anyhow::Result<Option<(TransportCipher, NegotiatedStreamConfig, Vec<u8>)>> {
    let mut hs = HandshakeSession::new_initiator(params.client_kp)?;
    let m1 = hs.write_message(&serde_json::to_vec(params.caps)?)?;
    let mut buf = vec![0u8; 65536];

    let neg_bytes = loop {
        if should_abort() {
            return Ok(None);
        }
        let init_pkt = encode_packet(
            &PacketHeader::new(PacketType::HandshakeInit, params.session_id, 1),
            &m1,
        );
        sock.send_to(&init_pkt, params.host_addr).await?;

        let deadline = Instant::now() + Duration::from_millis(1200);
        let resp_opt = loop {
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                break None;
            }
            let Ok(Ok((len, _))) = tokio::time::timeout(rem, sock.recv_from(&mut buf)).await else {
                break None;
            };
            if let Ok((hdr, payload)) = PacketHeader::decode(&buf[..len]) {
                if hdr.packet_type == PacketType::HandshakeResp
                    && hdr.session_id == params.session_id
                {
                    break Some(hs.read_message(payload)?);
                }
            }
        };
        if let Some(bytes) = resp_opt {
            break bytes;
        }
    };

    let negotiated: NegotiatedStreamConfig = serde_json::from_slice(&neg_bytes)?;
    let m3 = hs.write_message(params.ready_tag)?;
    let fin_pkt = encode_packet(
        &PacketHeader::new(PacketType::HandshakeFin, params.session_id, 2),
        &m3,
    );
    sock.send_to(&fin_pkt, params.host_addr).await?;

    let (cipher, remote_static) = hs.into_transport()?;
    if let Some(expected) = params.expected_remote_pubkey {
        if !expected.is_empty() && remote_static.as_slice() != expected {
            anyhow::bail!(
                "Noise_XX remote static key mismatch (expected={}, got={}; possible MITM or stale key)",
                short_key_id(expected),
                short_key_id(&remote_static)
            );
        }
    }
    Ok(Some((cipher, negotiated, remote_static)))
}

/// Serializes `msg` as JSON, encrypts with `cipher` using `seq` as nonce, and wraps in an Aether packet.
pub fn encode_encrypted_json<T: Serialize>(
    cipher: &TransportCipher,
    pkt_type: PacketType,
    session_id: u32,
    seq: u32,
    msg: &T,
) -> anyhow::Result<Bytes> {
    let json = serde_json::to_vec(msg)?;
    let ct = cipher.encrypt_with_nonce(seq as u64, &json)?;
    Ok(encode_packet(
        &PacketHeader::new(pkt_type, session_id, seq),
        &ct,
    ))
}

pub fn encode_input_packet(
    cipher: &TransportCipher,
    session_id: u32,
    seq: u32,
    ev: &InputEvent,
) -> anyhow::Result<Bytes> {
    encode_encrypted_json(cipher, PacketType::InputState, session_id, seq, ev)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_key_id_is_deterministic_8_hex() {
        let a = short_key_id(&[1u8; 32]);
        let b = short_key_id(&[1u8; 32]);
        let c = short_key_id(&[2u8; 32]);
        assert_eq!(a.len(), 8);
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
}
