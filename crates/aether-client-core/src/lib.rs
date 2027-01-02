pub mod connect;
pub mod handshake;
pub mod session;

pub use connect::{connect_to_host, ConnectParams, ConnectTarget, ConnectedHost};
pub use handshake::{
    encode_encrypted_json, encode_input_packet, perform_client_handshake, ClientHandshakeParams,
};
pub use session::{ClientEvent, FirstPacketInfo, StreamSession};

use aether_proto::{decode_fec_shards, FeedbackPacket};
use std::collections::HashMap;
use std::time::Instant;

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

#[cfg(test)]
mod tests {
    use super::*;
    use aether_proto::{
        compute_parity_shards, encode_packet, AetherKeypair, FecEncoder, HandshakeSession,
        PacketHeader, PacketType,
    };
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::net::UdpSocket;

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
                if (cidx == 0 && sidx == 0) || (cidx == 1 && sidx == 1) {
                    continue;
                }
                let mut pkt = Vec::with_capacity(9 + shard.len());
                pkt.extend_from_slice(&5u32.to_be_bytes());
                pkt.extend_from_slice(&[cidx as u8, num_chunks as u8, sidx as u8, data_shards as u8, parity_shards as u8]);
                pkt.extend_from_slice(&shard);
                all_shards.push(pkt);
            }
        }
        let frame = all_shards.into_iter().rev().filter_map(|p| reassembler.push_shard(&p)).last().unwrap();
        assert_eq!((frame.frame_id, frame.data, frame.skipped_frames), (5, frame_data, 0));
    }

    #[test]
    fn reassembler_detects_frame_gaps_and_abr_loss() {
        let mut r = VideoReassembler::new();
        for fid in [1u32, 4u32] {
            let shards = FecEncoder::new(1, 1).unwrap().encode_frame(b"hello-frame").unwrap();
            let mut pkt = fid.to_be_bytes().to_vec();
            pkt.extend_from_slice(&[0, 1, 0, 1, 1]);
            pkt.extend_from_slice(&shards[0]);
            if let Some(res) = r.push_shard(&pkt) {
                if fid == 4 { assert_eq!(res.skipped_frames, 2); }
            }
        }
        let mut tracker = AbrFeedbackTracker::new();
        tracker.on_frame(0);
        tracker.on_frame(1);
        assert_eq!(tracker.take_feedback(10, 12_000).loss_rate_ppm, 333_333);
        assert_eq!(tracker.take_feedback(10, 12_000).loss_rate_ppm, 0);
    }

    #[tokio::test]
    async fn connect_direct_and_loopback_session() {
        let kp = AetherKeypair::generate().unwrap();
        let res = connect_to_host(ConnectParams {
            target: ConnectTarget::Direct { addr: "127.0.0.1".into() },
            client_kp: &kp, session_id: 42, recv_buf_bytes: 65536, send_buf_bytes: 65536, punch_timeout: Duration::from_secs(1),
        }, || false, |_| {}).await.unwrap().unwrap();
        assert_eq!(res.host_addr, "127.0.0.1:48000".parse().unwrap());

        let (host_kp, client_kp) = (AetherKeypair::generate().unwrap(), AetherKeypair::generate().unwrap());
        let (mut init, mut resp) = (HandshakeSession::new_initiator(&client_kp).unwrap(), HandshakeSession::new_responder(&host_kp).unwrap());
        let m1 = init.write_message(b"m1").unwrap(); resp.read_message(&m1).unwrap();
        let m2 = resp.write_message(b"m2").unwrap(); init.read_message(&m2).unwrap();
        let m3 = init.write_message(b"m3").unwrap(); resp.read_message(&m3).unwrap();
        let ((client_cipher, _), (host_cipher, _)) = (init.into_transport().unwrap(), resp.into_transport().unwrap());
        let host_sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let client_sock = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let shards = FecEncoder::new(1, 1).unwrap().encode_frame(b"frame-payload").unwrap();
        let mut plain = 1u32.to_be_bytes().to_vec();
        plain.extend_from_slice(&[0, 1, 0, 1, 1]); plain.extend_from_slice(&shards[0]);
        let pkt = encode_packet(&PacketHeader::new(PacketType::VideoShard, 777, 1), &host_cipher.encrypt_with_nonce(1, &plain).unwrap());
        host_sock.send_to(&pkt, client_sock.local_addr().unwrap()).await.unwrap();
        let mut sess = StreamSession::new(client_sock, host_sock.local_addr().unwrap(), 777, client_cipher);
        assert!(matches!(&sess.poll_packets(Duration::from_millis(200)).await[0], ClientEvent::VideoFrame(f) if f.data == b"frame-payload"));
        sess.send_disconnect().await;
        let mut rx_buf = [0u8; 64];
        let (n, _) = tokio::time::timeout(Duration::from_millis(200), host_sock.recv_from(&mut rx_buf)).await.unwrap().unwrap();
        assert_eq!(PacketHeader::decode(&rx_buf[..n]).unwrap().0.packet_type, PacketType::Disconnect);
    }
}
