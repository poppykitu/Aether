use crate::{encode_encrypted_json, encode_input_packet, ReassembledFrame, VideoReassembler};
use aether_proto::{
    encode_packet, ControlMessage, DisplayInfo, FeedbackPacket, InputEvent, PacketHeader,
    PacketType, TransportCipher,
};
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;

/// Decoded/decrypted events emitted by [`StreamSession::poll_packets`].
#[derive(Debug)]
pub enum ClientEvent {
    VideoFrame(ReassembledFrame),
    AudioFrame {
        sequence: u32,
        payload: Vec<u8>,
    },
    RumbleFeedback {
        player_index: u8,
        left_motor: u16,
        right_motor: u16,
    },
    CursorShape {
        width: u16,
        height: u16,
        hotspot_x: u16,
        hotspot_y: u16,
        rgba: Vec<u8>,
    },
    DisplayList {
        displays: Vec<DisplayInfo>,
        active_index: u32,
        vdd_attached: bool,
        monitors_blanked: bool,
    },
    Pong {
        sequence: u32,
        rtt_us: u32,
    },
    DecryptError {
        packet_type: PacketType,
        sequence: u32,
        len: usize,
    },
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

struct CursorShapeAssembler {
    shape_id: u32,
    width: u16,
    height: u16,
    hotspot_x: u16,
    hotspot_y: u16,
    chunk_count: u16,
    received: Vec<bool>,
    chunks: Vec<Vec<u8>>,
}

impl CursorShapeAssembler {
    fn new() -> Self {
        Self {
            shape_id: 0,
            width: 0,
            height: 0,
            hotspot_x: 0,
            hotspot_y: 0,
            chunk_count: 0,
            received: Vec::new(),
            chunks: Vec::new(),
        }
    }

    fn push_chunk(&mut self, pt: &[u8]) -> Option<ClientEvent> {
        if pt.len() < 16 {
            return None;
        }
        let shape_id = u32::from_le_bytes([pt[0], pt[1], pt[2], pt[3]]);
        let width = u16::from_le_bytes([pt[4], pt[5]]);
        let height = u16::from_le_bytes([pt[6], pt[7]]);
        let hotspot_x = u16::from_le_bytes([pt[8], pt[9]]);
        let hotspot_y = u16::from_le_bytes([pt[10], pt[11]]);
        let chunk_idx = u16::from_le_bytes([pt[12], pt[13]]);
        let chunk_count = u16::from_le_bytes([pt[14], pt[15]]);
        if width == 0
            || height == 0
            || width > 128
            || height > 128
            || chunk_count == 0
            || chunk_count > 64
            || chunk_idx >= chunk_count
        {
            return None;
        }
        if shape_id != self.shape_id || chunk_count != self.chunk_count {
            self.shape_id = shape_id;
            self.width = width;
            self.height = height;
            self.hotspot_x = hotspot_x;
            self.hotspot_y = hotspot_y;
            self.chunk_count = chunk_count;
            self.received = vec![false; chunk_count as usize];
            self.chunks = vec![Vec::new(); chunk_count as usize];
        }
        let idx = chunk_idx as usize;
        self.received[idx] = true;
        self.chunks[idx] = pt[16..].to_vec();
        if self.received.iter().all(|r| *r) {
            let expected = (self.width as usize) * (self.height as usize) * 4;
            let mut rgba = Vec::with_capacity(expected);
            for c in &self.chunks {
                rgba.extend_from_slice(c);
            }
            self.received.fill(false);
            if rgba.len() == expected {
                return Some(ClientEvent::CursorShape {
                    width: self.width,
                    height: self.height,
                    hotspot_x: self.hotspot_x.min(self.width.saturating_sub(1)),
                    hotspot_y: self.hotspot_y.min(self.height.saturating_sub(1)),
                    rgba,
                });
            }
        }
        None
    }
}

/// Shared client-side UDP transport & reassembly pump used by both PC and Android clients.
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
    pub fn new(
        sock: Arc<UdpSocket>,
        host_addr: SocketAddr,
        session_id: u32,
        cipher: TransportCipher,
    ) -> Self {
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

    pub fn last_completed_frame_id(&self) -> u32 {
        self.reassembler.last_completed_frame_id()
    }

    pub fn fec_errors(&self) -> u64 {
        self.reassembler.fec_errors
    }

    pub fn last_rtt_us(&self) -> u32 {
        self.last_rtt_us
    }

    pub fn has_rtt_sample(&self) -> bool {
        self.has_rtt_sample
    }

    pub fn jitter_us(&self) -> u32 {
        self.jitter_us
    }

    pub fn last_video_proc_us(&self) -> u32 {
        self.last_video_proc_us
    }

    pub fn has_video_proc_sample(&self) -> bool {
        self.has_video_proc_sample
    }

    /// Consumes the current metrics window and returns `(udp_packet_loss_pct, rx_bytes_delta)`.
    pub fn take_metrics_window(&mut self) -> (f32, u64) {
        let bytes_delta = self.rx_bytes.saturating_sub(self.prev_window_rx_bytes);
        self.prev_window_rx_bytes = self.rx_bytes;

        let loss_pct = if self.max_media_seq > self.window_start_media_seq {
            let expected = self.max_media_seq.wrapping_sub(self.window_start_media_seq) as u64;
            let received = self.media_rx_window;
            let lost = expected.saturating_sub(received);
            ((lost as f32) * 100.0 / (expected as f32)).clamp(0.0, 100.0)
        } else {
            0.0
        };
        self.window_start_media_seq = self.max_media_seq;
        self.media_rx_window = 0;
        (loss_pct, bytes_delta)
    }

    pub fn first_packet(&self) -> Option<&FirstPacketInfo> {
        self.first_packet.as_ref()
    }

    pub async fn send_input(&mut self, ev: &InputEvent) {
        if let Ok(pkt) = encode_input_packet(&self.cipher, self.session_id, self.input_seq, ev) {
            self.input_seq = self.input_seq.wrapping_add(1);
            let _ = self.sock.send_to(&pkt, self.host_addr).await;
        }
    }

    pub async fn send_mic_frame(&mut self, payload: &[u8]) {
        if let Ok(ct) = self
            .cipher
            .encrypt_with_nonce(self.input_seq as u64, payload)
        {
            let pkt = encode_packet(
                &PacketHeader::new(PacketType::MicFrame, self.session_id, self.input_seq),
                &ct,
            );
            self.input_seq = self.input_seq.wrapping_add(1);
            let _ = self.sock.send_to(&pkt, self.host_addr).await;
        }
    }

    pub async fn send_control(&mut self, msg: &ControlMessage) {
        if let Ok(payload) = serde_json::to_vec(msg) {
            if let Ok(ct) = self
                .cipher
                .encrypt_with_nonce(self.input_seq as u64, &payload)
            {
                let pkt = encode_packet(
                    &PacketHeader::new(PacketType::ControlReliable, self.session_id, self.input_seq),
                    &ct,
                );
                self.input_seq = self.input_seq.wrapping_add(1);
                let _ = self.sock.send_to(&pkt, self.host_addr).await;
            }
        }
    }

    pub async fn send_feedback(&mut self, fb: &FeedbackPacket) {
        if let Ok(pkt) = encode_encrypted_json(
            &self.cipher,
            PacketType::Feedback,
            self.session_id,
            self.input_seq,
            fb,
        ) {
            self.input_seq = self.input_seq.wrapping_add(1);
            let _ = self.sock.send_to(&pkt, self.host_addr).await;
        }
    }

    pub async fn send_keepalive_ping(&mut self) {
        let seq = self.input_seq;
        let ping = encode_packet(
            &PacketHeader::new(PacketType::Ping, self.session_id, seq),
            b"KA",
        );
        self.input_seq = self.input_seq.wrapping_add(1);
        if self.pending_pings.len() >= 16 {
            self.pending_pings.pop_front();
        }
        self.pending_pings.push_back((seq, Instant::now()));
        let _ = self.sock.send_to(&ping, self.host_addr).await;
    }

    pub async fn send_disconnect(&mut self) {
        let bye = encode_packet(
            &PacketHeader::new(PacketType::Disconnect, self.session_id, self.input_seq),
            b"BYE",
        );
        for _ in 0..3 {
            let _ = self.sock.send_to(&bye, self.host_addr).await;
        }
    }

    /// Waits up to `wait` until the underlying UDP socket becomes readable.
    pub async fn wait_readable(&self, wait: Duration) {
        let _ = tokio::time::timeout(wait, self.sock.readable()).await;
    }

    /// Drains all currently queued UDP packets without blocking and returns decoded events.
    pub fn try_drain_packets(&mut self) -> Vec<ClientEvent> {
        let mut raw_pkts = Vec::new();
        while let Ok((plen, pfrom)) = self.sock.try_recv_from(&mut self.buf) {
            raw_pkts.push((self.buf[..plen].to_vec(), pfrom));
        }
        self.decode_raw_packets(raw_pkts)
    }

    /// Waits up to `wait` for the first UDP packet, drains any queued packets without blocking,
    /// and returns decoded/decrypted [`ClientEvent`] items.
    pub async fn poll_packets(&mut self, wait: Duration) -> Vec<ClientEvent> {
        let mut raw_pkts = Vec::new();
        if let Ok(Ok((rlen, rfrom))) =
            tokio::time::timeout(wait, self.sock.recv_from(&mut self.buf)).await
        {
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
            let Ok((rhdr, rpayload)) = PacketHeader::decode(&raw) else {
                continue;
            };
            if self.first_packet.is_none() {
                self.first_packet = Some(FirstPacketInfo {
                    from: from_addr,
                    packet_type: rhdr.packet_type,
                    session_id: rhdr.session_id,
                    sequence: rhdr.sequence,
                    len: raw.len(),
                });
            }
            if rhdr.session_id != self.session_id {
                continue;
            }
            match rhdr.packet_type {
                PacketType::VideoShard => {
                    self.rx_shards += 1;
                    self.record_media_seq(rhdr.sequence);
                    match self
                        .cipher
                        .decrypt_with_nonce(rhdr.sequence as u64, rpayload)
                    {
                        Ok(pt) => {
                            if let Some(frame) = self.reassembler.push_shard(&pt) {
                                events.push(ClientEvent::VideoFrame(frame));
                            }
                        }
                        Err(_) => events.push(ClientEvent::DecryptError {
                            packet_type: PacketType::VideoShard,
                            sequence: rhdr.sequence,
                            len: rpayload.len(),
                        }),
                    }
                }
                PacketType::AudioFrame => {
                    self.record_media_seq(rhdr.sequence);
                    if let Ok(pt) = self
                        .cipher
                        .decrypt_with_nonce(rhdr.sequence as u64, rpayload)
                    {
                        events.push(ClientEvent::AudioFrame {
                            sequence: rhdr.sequence,
                            payload: pt,
                        });
                    }
                }
                PacketType::Pong => {
                    if rpayload.len() >= 4 {
                        self.last_video_proc_us = u32::from_le_bytes([
                            rpayload[0],
                            rpayload[1],
                            rpayload[2],
                            rpayload[3],
                        ]);
                        self.has_video_proc_sample = true;
                    }
                    if let Some(pos) = self
                        .pending_pings
                        .iter()
                        .position(|(seq, _)| *seq == rhdr.sequence)
                    {
                        if let Some((_, sent_at)) = self.pending_pings.remove(pos) {
                            let rtt_us = sent_at.elapsed().as_micros().min(10_000_000) as u32;
                            if self.has_rtt_sample {
                                let diff = self.last_rtt_us.abs_diff(rtt_us);
                                self.jitter_us =
                                    ((self.jitter_us as u64 * 15 + diff as u64) / 16) as u32;
                                self.last_rtt_us =
                                    ((self.last_rtt_us as u64 * 3 + rtt_us as u64) / 4) as u32;
                            } else {
                                self.last_rtt_us = rtt_us;
                                self.jitter_us = 0;
                                self.has_rtt_sample = true;
                            }
                            events.push(ClientEvent::Pong {
                                sequence: rhdr.sequence,
                                rtt_us,
                            });
                        }
                    }
                }
                PacketType::RumbleFeedback => {
                    if let Ok(pt) = self
                        .cipher
                        .decrypt_with_nonce(rhdr.sequence as u64, rpayload)
                    {
                        if pt.len() == 5 {
                            events.push(ClientEvent::RumbleFeedback {
                                player_index: pt[0],
                                left_motor: (pt[1] as u16) * 257,
                                right_motor: (pt[2] as u16) * 257,
                            });
                        }
                    }
                }
                PacketType::CursorShape => {
                    if let Ok(pt) = self
                        .cipher
                        .decrypt_with_nonce(rhdr.sequence as u64, rpayload)
                    {
                        if let Some(ev) = self.cursor_assembler.push_chunk(&pt) {
                            events.push(ev);
                        }
                    }
                }
                PacketType::ControlReliable => {
                    if let Ok(pt) = self
                        .cipher
                        .decrypt_with_nonce(rhdr.sequence as u64, rpayload)
                    {
                        if let Ok(ControlMessage::DisplayList {
                            displays,
                            active_index,
                            vdd_attached,
                            monitors_blanked,
                        }) = serde_json::from_slice::<ControlMessage>(&pt)
                        {
                            events.push(ClientEvent::DisplayList {
                                displays,
                                active_index,
                                vdd_attached,
                                monitors_blanked,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        events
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
