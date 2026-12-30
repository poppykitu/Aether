use crate::{encode_encrypted_json, encode_input_packet, ReassembledFrame, VideoReassembler};
use aether_proto::{
    encode_packet, FeedbackPacket, InputEvent, PacketHeader, PacketType, TransportCipher,
};
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;

#[path = "cursor_assembler.rs"]
mod cursor_assembler;
use cursor_assembler::CursorShapeAssembler;

/// Decoded/decrypted events emitted by [`StreamSession::poll_packets`].
#[derive(Debug)]
pub enum ClientEvent {
    VideoFrame(ReassembledFrame),
    AudioFrame { sequence: u32, payload: Vec<u8> },
    RumbleFeedback { player_index: u8, left_motor: u16, right_motor: u16 },
    CursorShape { width: u16, height: u16, hotspot_x: u16, hotspot_y: u16, rgba: Vec<u8> },
    Pong { sequence: u32, rtt_us: u32 },
    DecryptError { packet_type: PacketType, sequence: u32, len: usize },
}

/// Summary of the first UDP packet received on a session (for diagnostics).
#[derive(Debug, Clone)]
pub struct FirstPacketInfo {
    pub from: SocketAddr,
    pub packet_type: PacketType,
    pub session_id: u32,
    pub sequence: u32,
    pub len: usize,
}

#[derive(serde::Serialize)]
struct DisplaySwitchCmd {
    switch_display: i32,
}

/// Shared client-side UDP transport & reassembly pump used by PC, macOS, and Android clients.
pub struct StreamSession {
    sock: Arc<UdpSocket>,
    host_addr: SocketAddr,
    session_id: u32,
    cipher: TransportCipher,
    reassembler: VideoReassembler,
    cursor_assembler: CursorShapeAssembler,
    input_seq: u32,
    buf: Vec<u8>,
    first_packet: Option<FirstPacketInfo>,
    pub rx_pkts: u64,
    pub rx_shards: u64,
    rx_bytes: u64,
    prev_window_rx_bytes: u64,
    pending_pings: VecDeque<(u32, Instant)>,
    last_rtt_us: u32,
    jitter_us: u32,
    has_rtt_sample: bool,
    last_video_proc_us: u32,
    has_video_proc_sample: bool,
    max_media_seq: u32,
    window_start_media_seq: u32,
    media_rx_window: u64,
}

impl StreamSession {
    pub fn new(sock: Arc<UdpSocket>, host_addr: SocketAddr, session_id: u32, cipher: TransportCipher) -> Self {
        Self {
            sock,
            host_addr,
            session_id,
            cipher,
            reassembler: VideoReassembler::new(),
            cursor_assembler: CursorShapeAssembler::new(),
            input_seq: 1,
            buf: vec![0u8; 65536],
            first_packet: None,
            rx_pkts: 0,
            rx_shards: 0,
            rx_bytes: 0,
            prev_window_rx_bytes: 0,
            pending_pings: VecDeque::with_capacity(16),
            last_rtt_us: 0,
            jitter_us: 0,
            has_rtt_sample: false,
            last_video_proc_us: 0,
            has_video_proc_sample: false,
            max_media_seq: 0,
            window_start_media_seq: 0,
            media_rx_window: 0,
        }
    }

    pub fn last_completed_frame_id(&self) -> u32 { self.reassembler.last_completed_frame_id() }
    pub fn fec_errors(&self) -> u64 { self.reassembler.fec_errors }
    pub fn last_rtt_us(&self) -> u32 { self.last_rtt_us }
    pub fn has_rtt_sample(&self) -> bool { self.has_rtt_sample }
    pub fn jitter_us(&self) -> u32 { self.jitter_us }
    pub fn last_video_proc_us(&self) -> u32 { self.last_video_proc_us }
    pub fn has_video_proc_sample(&self) -> bool { self.has_video_proc_sample }
    pub fn first_packet(&self) -> Option<&FirstPacketInfo> { self.first_packet.as_ref() }

    /// Consumes the current metrics window and returns `(udp_packet_loss_pct, rx_bytes_delta)`.
    pub fn take_metrics_window(&mut self) -> (f32, u64) {
        let bytes_delta = self.rx_bytes.saturating_sub(self.prev_window_rx_bytes);
        self.prev_window_rx_bytes = self.rx_bytes;
        let loss_pct = if self.max_media_seq > self.window_start_media_seq {
            let expected = self.max_media_seq.wrapping_sub(self.window_start_media_seq) as u64;
            let lost = expected.saturating_sub(self.media_rx_window);
            ((lost as f32) * 100.0 / (expected as f32)).clamp(0.0, 100.0)
        } else {
            0.0
        };
        self.window_start_media_seq = self.max_media_seq;
        self.media_rx_window = 0;
        (loss_pct, bytes_delta)
    }

    pub async fn send_input(&mut self, ev: &InputEvent) {
        if let Ok(pkt) = encode_input_packet(&self.cipher, self.session_id, self.input_seq, ev) {
            self.input_seq = self.input_seq.wrapping_add(1);
            let _ = self.sock.send_to(&pkt, self.host_addr).await;
        }
    }

    pub async fn send_mic_frame(&mut self, payload: &[u8]) {
        if let Ok(ct) = self.cipher.encrypt_with_nonce(self.input_seq as u64, payload) {
            let pkt = encode_packet(&PacketHeader::new(PacketType::MicFrame, self.session_id, self.input_seq), &ct);
            self.input_seq = self.input_seq.wrapping_add(1);
            let _ = self.sock.send_to(&pkt, self.host_addr).await;
        }
    }

    pub async fn send_feedback(&mut self, fb: &FeedbackPacket) {
        if let Ok(pkt) = encode_encrypted_json(&self.cipher, PacketType::Feedback, self.session_id, self.input_seq, fb) {
            self.input_seq = self.input_seq.wrapping_add(1);
            let _ = self.sock.send_to(&pkt, self.host_addr).await;
        }
    }

    /// Requests an instant in-session Host display switch (`-1` = VDD, `>= 0` = DXGI `output_index`)
    /// without tearing down the session or colliding with `ControlReliable` nonces.
    pub async fn send_display_switch(&mut self, target: i32) {
        let cmd = DisplaySwitchCmd { switch_display: target };
        for _ in 0..2 {
            if let Ok(pkt) = encode_encrypted_json(&self.cipher, PacketType::Feedback, self.session_id, self.input_seq, &cmd) {
                self.input_seq = self.input_seq.wrapping_add(1);
                let _ = self.sock.send_to(&pkt, self.host_addr).await;
            }
        }
    }

    pub async fn send_keepalive_ping(&mut self) {
        let seq = self.input_seq;
        let ping = encode_packet(&PacketHeader::new(PacketType::Ping, self.session_id, seq), b"KA");
        self.input_seq = self.input_seq.wrapping_add(1);
        if self.pending_pings.len() >= 16 {
            self.pending_pings.pop_front();
        }
        self.pending_pings.push_back((seq, Instant::now()));
        let _ = self.sock.send_to(&ping, self.host_addr).await;
    }

    pub async fn send_disconnect(&mut self) {
        let bye = encode_packet(&PacketHeader::new(PacketType::Disconnect, self.session_id, self.input_seq), b"BYE");
        for _ in 0..3 {
            let _ = self.sock.send_to(&bye, self.host_addr).await;
        }
    }

    pub async fn wait_readable(&self, wait: Duration) {
        let _ = tokio::time::timeout(wait, self.sock.readable()).await;
    }

    pub fn try_drain_packets(&mut self) -> Vec<ClientEvent> {
        let mut raw_pkts = Vec::new();
        while let Ok((plen, pfrom)) = self.sock.try_recv_from(&mut self.buf) {
            raw_pkts.push((self.buf[..plen].to_vec(), pfrom));
        }
        self.decode_raw_packets(raw_pkts)
    }

    pub async fn poll_packets(&mut self, wait: Duration) -> Vec<ClientEvent> {
        let mut raw_pkts = Vec::new();
        if let Ok(Ok((rlen, rfrom))) = tokio::time::timeout(wait, self.sock.recv_from(&mut self.buf)).await {
            raw_pkts.push((self.buf[..rlen].to_vec(), rfrom));
            while let Ok((plen, pfrom)) = self.sock.try_recv_from(&mut self.buf) {
                raw_pkts.push((self.buf[..plen].to_vec(), pfrom));
            }
        }
        self.decode_raw_packets(raw_pkts)
    }

    fn decode_raw_packets(&mut self, raw_pkts: Vec<(Vec<u8>, SocketAddr)>) -> Vec<ClientEvent> {
        let mut events = Vec::new();
        for (raw, from_addr) in raw_pkts {
            self.rx_pkts += 1;
            self.rx_bytes += raw.len() as u64;
            let Ok((rhdr, rpayload)) = PacketHeader::decode(&raw) else { continue; };
            if self.first_packet.is_none() {
                self.first_packet = Some(FirstPacketInfo {
                    from: from_addr, packet_type: rhdr.packet_type, session_id: rhdr.session_id,
                    sequence: rhdr.sequence, len: raw.len(),
                });
            }
            if rhdr.session_id != self.session_id { continue; }
            match rhdr.packet_type {
                PacketType::VideoShard => {
                    self.rx_shards += 1;
                    self.record_media_seq(rhdr.sequence);
                    match self.cipher.decrypt_with_nonce(rhdr.sequence as u64, rpayload) {
                        Ok(pt) => if let Some(frame) = self.reassembler.push_shard(&pt) {
                            events.push(ClientEvent::VideoFrame(frame));
                        },
                        Err(_) => events.push(ClientEvent::DecryptError {
                            packet_type: PacketType::VideoShard, sequence: rhdr.sequence, len: rpayload.len(),
                        }),
                    }
                }
                PacketType::AudioFrame => {
                    self.record_media_seq(rhdr.sequence);
                    if let Ok(pt) = self.cipher.decrypt_with_nonce(rhdr.sequence as u64, rpayload) {
                        events.push(ClientEvent::AudioFrame { sequence: rhdr.sequence, payload: pt });
                    }
                }
                PacketType::Pong => self.handle_pong(rhdr.sequence, rpayload, &mut events),
                PacketType::RumbleFeedback => {
                    if let Ok(pt) = self.cipher.decrypt_with_nonce(rhdr.sequence as u64, rpayload) {
                        if pt.len() == 5 {
                            events.push(ClientEvent::RumbleFeedback {
                                player_index: pt[0], left_motor: (pt[1] as u16) * 257, right_motor: (pt[2] as u16) * 257,
                            });
                        }
                    }
                }
                PacketType::CursorShape => {
                    if let Ok(pt) = self.cipher.decrypt_with_nonce(rhdr.sequence as u64, rpayload) {
                        if let Some(ev) = self.cursor_assembler.push_chunk(&pt) { events.push(ev); }
                    }
                }
                _ => {}
            }
        }
        events
    }

    fn handle_pong(&mut self, seq: u32, rpayload: &[u8], events: &mut Vec<ClientEvent>) {
        if rpayload.len() >= 4 {
            self.last_video_proc_us = u32::from_le_bytes([rpayload[0], rpayload[1], rpayload[2], rpayload[3]]);
            self.has_video_proc_sample = true;
        }
        if let Some(pos) = self.pending_pings.iter().position(|(s, _)| *s == seq) {
            if let Some((_, sent_at)) = self.pending_pings.remove(pos) {
                let rtt_us = sent_at.elapsed().as_micros().min(10_000_000) as u32;
                if self.has_rtt_sample {
                    let diff = self.last_rtt_us.abs_diff(rtt_us);
                    self.jitter_us = ((self.jitter_us as u64 * 15 + diff as u64) / 16) as u32;
                    self.last_rtt_us = ((self.last_rtt_us as u64 * 3 + rtt_us as u64) / 4) as u32;
                } else {
                    self.last_rtt_us = rtt_us;
                    self.jitter_us = 0;
                    self.has_rtt_sample = true;
                }
                events.push(ClientEvent::Pong { sequence: seq, rtt_us });
            }
        }
    }

    fn record_media_seq(&mut self, seq: u32) {
        if self.max_media_seq == 0 {
            self.max_media_seq = seq;
            self.window_start_media_seq = seq.saturating_sub(1);
        } else if seq > self.max_media_seq && seq.wrapping_sub(self.max_media_seq) < 100_000 {
            self.max_media_seq = seq;
        }
        self.media_rx_window += 1;
    }
}
