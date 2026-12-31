pub mod connect;
pub mod session;

pub use connect::{connect_to_host, ConnectParams, ConnectTarget, ConnectedHost};
pub use session::{ClientEvent, FirstPacketInfo, StreamSession};

use aether_proto::{
    decode_fec_shards, encode_packet, AetherKeypair, DecoderCapabilities, FeedbackPacket,
    HandshakeSession, InputEvent, NegotiatedStreamConfig, PacketHeader, PacketType,
    TransportCipher,
};
use bytes::Bytes;
use serde::Serialize;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;

struct ChunkBuffer {
    data_shards: usize,
    parity_shards: usize,
    shards: Vec<Option<Vec<u8>>>,
}

#[derive(Debug, Clone)]
pub struct ReassembledFrame {
    pub frame_id: u32,
    pub data: Vec<u8>,
    pub skipped_frames: u64,
    pub fec_us: u128,
}

/// Reassembles multi-chunk, Reed-Solomon FEC-protected `VideoShard` payloads into complete frames.
pub struct VideoReassembler {
    chunk_shards: HashMap<(u32, u8), ChunkBuffer>,
    completed_chunks: HashMap<u32, Vec<Option<Vec<u8>>>>,
    last_completed_frame_id: u32,
    pub fec_errors: u64,
}

impl Default for VideoReassembler {
    fn default() -> Self {
        Self::new()
    }
}

impl VideoReassembler {
    pub fn new() -> Self {
        Self {
            chunk_shards: HashMap::new(),
            completed_chunks: HashMap::new(),
            last_completed_frame_id: 0,
            fec_errors: 0,
        }
    }

    pub fn last_completed_frame_id(&self) -> u32 {
        self.last_completed_frame_id
    }

    /// Feeds one decrypted `VideoShard` payload. Returns `Some(ReassembledFrame)` once all
    /// chunks of a frame have been recovered.
    pub fn push_shard(&mut self, pt: &[u8]) -> Option<ReassembledFrame> {
        if pt.len() <= 9 {
            return None;
        }
        let frame_id = u32::from_be_bytes([pt[0], pt[1], pt[2], pt[3]]);
        let chunk_idx = pt[4];
        let num_chunks = pt[5] as usize;
        let shard_idx = pt[6] as usize;
        let data_shards = pt[7] as usize;
        let parity_shards = pt[8] as usize;
        let total_shards = data_shards + parity_shards;

        if frame_id <= self.last_completed_frame_id
            || num_chunks == 0
            || (chunk_idx as usize) >= num_chunks
            || data_shards == 0
            || shard_idx >= total_shards
        {
            return None;
        }

        let entry = self
            .chunk_shards
            .entry((frame_id, chunk_idx))
            .or_insert_with(|| ChunkBuffer {
                data_shards,
                parity_shards,
                shards: vec![None; total_shards],
            });
        if entry.shards.len() != total_shards {
            return None;
        }
        entry.shards[shard_idx] = Some(pt[9..].to_vec());

        if entry.shards.iter().filter(|s| s.is_some()).count() < entry.data_shards {
            return None;
        }

        let fb = self.chunk_shards.remove(&(frame_id, chunk_idx))?;
        let t_fec = Instant::now();
        let chunk_bytes = match decode_fec_shards(fb.data_shards, fb.parity_shards, fb.shards) {
            Ok(b) => b,
            Err(_) => {
                self.fec_errors += 1;
                return None;
            }
        };
        let fec_us = t_fec.elapsed().as_micros();

        let cvec = self
            .completed_chunks
            .entry(frame_id)
            .or_insert_with(|| vec![None; num_chunks]);
        if cvec.len() != num_chunks {
            return None;
        }
        cvec[chunk_idx as usize] = Some(chunk_bytes);

        if !cvec.iter().all(|c| c.is_some()) {
            return None;
        }

        let full_chunks = self.completed_chunks.remove(&frame_id)?;
        let total_len: usize = full_chunks
            .iter()
            .map(|c| c.as_ref().map_or(0, |v| v.len()))
            .sum();
        let mut frame_bytes = Vec::with_capacity(total_len);
        for ch in full_chunks.into_iter().flatten() {
            frame_bytes.extend_from_slice(&ch);
        }

        let prev_frame = self.last_completed_frame_id;
        self.last_completed_frame_id = frame_id;
        let skipped_frames = if prev_frame > 0 && frame_id > prev_frame + 1 {
            (frame_id - prev_frame - 1) as u64
        } else {
            0
        };

        self.chunk_shards.retain(|&(id, _), _| id + 2 > frame_id);
        self.completed_chunks.retain(|&id, _| id + 2 > frame_id);

        Some(ReassembledFrame {
            frame_id,
            data: frame_bytes,
            skipped_frames,
            fec_us,
        })
    }
}

/// Tracks frame arrival jitter and loss rate over a window to produce `FeedbackPacket`s.
pub struct AbrFeedbackTracker {
    last_frame_arrival: Option<Instant>,
    jitter_us_ema: f64,
    window_decoded: u64,
    window_dropped: u64,
}

impl Default for AbrFeedbackTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl AbrFeedbackTracker {
    pub fn new() -> Self {
        Self {
            last_frame_arrival: None,
            jitter_us_ema: 1_000.0,
            window_decoded: 0,
            window_dropped: 0,
        }
    }

    pub fn on_frame(&mut self, skipped_frames: u64) {
        let now = Instant::now();
        if let Some(prev) = self.last_frame_arrival {
            let delta_us = now.duration_since(prev).as_micros() as f64;
            if delta_us < 100_000.0 {
                let diff = (delta_us - 16_667.0).abs();
                self.jitter_us_ema += (diff - self.jitter_us_ema) / 16.0;
            }
        }
        self.last_frame_arrival = Some(now);
        self.window_decoded += 1;
        self.window_dropped += skipped_frames;
    }

    pub fn jitter_us(&self) -> u32 {
        (self.jitter_us_ema.round() as u32).min(200_000)
    }

    pub fn take_feedback(&mut self, last_good_frame_id: u32, rtt_us: u32) -> FeedbackPacket {
        let total = self.window_decoded + self.window_dropped;
        let loss_rate_ppm = if total > 0 {
            ((self.window_dropped * 1_000_000) / total.max(1)) as u32
        } else {
            0
        };
        self.window_decoded = 0;
        self.window_dropped = 0;
        FeedbackPacket {
            rtt_us,
            jitter_us: self.jitter_us(),
            loss_rate_ppm,
            last_good_frame_id,
        }
    }
}

pub struct ClientHandshakeParams<'a> {
    pub host_addr: SocketAddr,
    pub session_id: u32,
    pub client_kp: &'a AetherKeypair,
    pub caps: &'a DecoderCapabilities,
    pub ready_tag: &'a [u8],
    pub expected_remote_pubkey: Option<&'a [u8]>,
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

    const RETRY_TIMEOUTS_MS: [u64; 5] = [150, 250, 450, 800, 1200];
    let mut attempt = 0usize;
    let neg_bytes = loop {
        if should_abort() {
            return Ok(None);
        }
        let init_pkt = encode_packet(
            &PacketHeader::new(PacketType::HandshakeInit, params.session_id, 1),
            &m1,
        );
        sock.send_to(&init_pkt, params.host_addr).await?;

        let wait_ms = RETRY_TIMEOUTS_MS[attempt.min(RETRY_TIMEOUTS_MS.len() - 1)];
        attempt = attempt.saturating_add(1);
        let deadline = Instant::now() + Duration::from_millis(wait_ms);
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
            anyhow::bail!("Noise_XX remote static key mismatch (possible MITM or stale key)");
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
    use aether_proto::{compute_parity_shards, FecEncoder};
    use std::sync::Arc;

    #[test]
    fn reassembler_recovers_multi_chunk_frame_with_loss() {
        let mut reassembler = VideoReassembler::new();
        let frame_data: Vec<u8> = (0..10_000).map(|i| (i % 251) as u8).collect();
        let chunks: Vec<&[u8]> = frame_data.chunks(5000).collect();
        let num_chunks = chunks.len();

        let mut all_shards = Vec::new();
        for (cidx, chunk) in chunks.iter().enumerate() {
            let data_shards = 4usize;
            let parity_shards = compute_parity_shards(data_shards, 20_000, true);
            let enc = FecEncoder::new(data_shards, parity_shards).unwrap();
            let shards = enc.encode_frame(chunk).unwrap();
            for (sidx, shard) in shards.into_iter().enumerate() {
                // Drop shard 0 of chunk 0 and shard 1 of chunk 1 to test FEC recovery
                if (cidx == 0 && sidx == 0) || (cidx == 1 && sidx == 1) {
                    continue;
                }
                let mut pkt = Vec::with_capacity(9 + shard.len());
                pkt.extend_from_slice(&5u32.to_be_bytes());
                pkt.push(cidx as u8);
                pkt.push(num_chunks as u8);
                pkt.push(sidx as u8);
                pkt.push(data_shards as u8);
                pkt.push(parity_shards as u8);
                pkt.extend_from_slice(&shard);
                all_shards.push(pkt);
            }
        }

        // Feed in reverse order to also verify out-of-order chunk/shard handling
        let mut out = None;
        for pkt in all_shards.into_iter().rev() {
            if let Some(frame) = reassembler.push_shard(&pkt) {
                out = Some(frame);
            }
        }
        let frame = out.expect("frame should be reassembled");
        assert_eq!(frame.frame_id, 5);
        assert_eq!(frame.data, frame_data);
        assert_eq!(frame.skipped_frames, 0);
    }

    #[test]
    fn reassembler_detects_frame_gaps() {
        let mut reassembler = VideoReassembler::new();
        for fid in [1u32, 4u32] {
            let enc = FecEncoder::new(1, 1).unwrap();
            let shards = enc.encode_frame(b"hello-frame").unwrap();
            let mut pkt = Vec::new();
            pkt.extend_from_slice(&fid.to_be_bytes());
            pkt.extend_from_slice(&[0, 1, 0, 1, 1]);
            pkt.extend_from_slice(&shards[0]);
            let res = reassembler.push_shard(&pkt).unwrap();
            if fid == 4 {
                assert_eq!(res.skipped_frames, 2);
            }
        }
    }

    #[test]
    fn abr_tracker_computes_loss_ppm() {
        let mut tracker = AbrFeedbackTracker::new();
        tracker.on_frame(0);
        tracker.on_frame(1); // 2 decoded, 1 skipped => 333_333 ppm
        let fb = tracker.take_feedback(10, 12_000);
        assert_eq!(fb.last_good_frame_id, 10);
        assert_eq!(fb.rtt_us, 12_000);
        assert_eq!(fb.loss_rate_ppm, 333_333);

        // Window reset check
        let fb2 = tracker.take_feedback(10, 12_000);
        assert_eq!(fb2.loss_rate_ppm, 0);
    }

    #[tokio::test]
    async fn connect_to_host_direct_defaults_port_48000() {
        let kp = AetherKeypair::generate().unwrap();
        let res = connect_to_host(
            ConnectParams {
                target: ConnectTarget::Direct {
                    addr: "127.0.0.1".into(),
                },
                client_kp: &kp,
                session_id: 42,
                recv_buf_bytes: 64 * 1024,
                send_buf_bytes: 64 * 1024,
                punch_timeout: Duration::from_secs(1),
            },
            || false,
            |_| {},
        )
        .await
        .unwrap()
        .expect("direct target should resolve");
        assert_eq!(res.host_addr, "127.0.0.1:48000".parse().unwrap());
        assert!(res.expected_host_pub.is_none());
    }

    #[tokio::test]
    async fn stream_session_loopback_decrypts_video_and_sends_disconnect() {
        let host_kp = AetherKeypair::generate().unwrap();
        let client_kp = AetherKeypair::generate().unwrap();
        let mut init = HandshakeSession::new_initiator(&client_kp).unwrap();
        let mut resp = HandshakeSession::new_responder(&host_kp).unwrap();
        let m1 = init.write_message(b"m1").unwrap();
        resp.read_message(&m1).unwrap();
        let m2 = resp.write_message(b"m2").unwrap();
        init.read_message(&m2).unwrap();
        let m3 = init.write_message(b"m3").unwrap();
        resp.read_message(&m3).unwrap();
        let (client_cipher, _) = init.into_transport().unwrap();
        let (host_cipher, _) = resp.into_transport().unwrap();

        let host_sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let client_sock = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let host_addr = host_sock.local_addr().unwrap();
        let client_addr = client_sock.local_addr().unwrap();

        let session_id = 777u32;
        let enc = FecEncoder::new(1, 1).unwrap();
        let shards = enc.encode_frame(b"frame-payload").unwrap();
        let mut plain = Vec::new();
        plain.extend_from_slice(&1u32.to_be_bytes());
        plain.extend_from_slice(&[0, 1, 0, 1, 1]);
        plain.extend_from_slice(&shards[0]);
        let ct = host_cipher.encrypt_with_nonce(1, &plain).unwrap();
        let pkt = encode_packet(
            &PacketHeader::new(PacketType::VideoShard, session_id, 1),
            &ct,
        );
        host_sock.send_to(&pkt, client_addr).await.unwrap();

        let mut sess = StreamSession::new(client_sock, host_addr, session_id, client_cipher);
        let events = sess.poll_packets(Duration::from_millis(200)).await;
        assert_eq!(events.len(), 1);
        match &events[0] {
            ClientEvent::VideoFrame(f) => assert_eq!(f.data, b"frame-payload"),
            other => panic!("expected VideoFrame, got {other:?}"),
        }

        sess.send_disconnect().await;
        let mut rx_buf = [0u8; 64];
        let (n, _) =
            tokio::time::timeout(Duration::from_millis(200), host_sock.recv_from(&mut rx_buf))
                .await
                .unwrap()
                .unwrap();
        let (hdr, _) = PacketHeader::decode(&rx_buf[..n]).unwrap();
        assert_eq!(hdr.packet_type, PacketType::Disconnect);
        assert_eq!(hdr.session_id, session_id);
    }
}
