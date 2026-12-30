use crate::capture::CaptureSource;
use crate::ipc::HostEventSink;
use aether_proto::{encode_packet, HostEvent, PacketHeader, PacketType, TransportCipher};
use aether_win_native::DxgiCapture;
use std::net::SocketAddr;
use std::sync::{
    atomic::{AtomicU32, AtomicU64, Ordering},
    Arc,
};
use std::time::Instant;
use tokio::net::UdpSocket;
use tracing::info;

pub(crate) struct DxgiCaptureSource {
    output_idx: u32,
    inner: Option<DxgiCapture>,
}

impl DxgiCaptureSource {
    pub(crate) fn new(output_idx: u32) -> Option<Self> {
        DxgiCapture::new(output_idx).map(|inner| Self {
            output_idx,
            inner: Some(inner),
        })
    }

    pub(crate) fn try_rebind(&mut self) -> bool {
        self.inner.as_mut().is_some_and(|cap| cap.rebind().is_ok())
    }

    pub(crate) fn repeat_last_frame(&mut self) -> Option<(*mut std::ffi::c_void, *mut std::ffi::c_void, u32, u32)> {
        self.inner.as_mut().and_then(|cap| cap.repeat_last_frame())
    }

    pub(crate) fn desktop_rect(&self) -> Option<(i32, i32, i32, i32)> {
        self.inner.as_ref().and_then(|cap| cap.desktop_rect())
    }

    pub(crate) fn take_cursor_shape(&self, last_gen: &mut u64) -> Option<(u32, u32, u32, u32, Vec<u8>)> {
        self.inner.as_ref().and_then(|cap| cap.take_cursor_shape(last_gen))
    }
}

impl CaptureSource for DxgiCaptureSource {
    type Frame = (*mut std::ffi::c_void, *mut std::ffi::c_void, u32, u32);

    fn acquire_frame(&mut self, timeout_ms: u32) -> Result<Option<Self::Frame>, i32> {
        match self.inner.as_mut() {
            Some(cap) => cap.acquire_frame(timeout_ms),
            None => Err(-2),
        }
    }

    fn release_frame(&mut self) {
        if let Some(cap) = self.inner.as_mut() {
            cap.release_frame();
        }
    }

    fn recreate(&mut self) -> Result<(), String> {
        if let Some(ref mut cap) = self.inner {
            if cap.rebind().is_ok() {
                return Ok(());
            }
        }
        self.inner = None;
        let fresh = DxgiCapture::new(self.output_idx)
            .ok_or_else(|| format!("DxgiCapture::new({}) returned None", self.output_idx))?;
        self.inner = Some(fresh);
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn send_cursor_shape_chunks(
    sock: &UdpSocket,
    cipher: &TransportCipher,
    session_id: u32,
    peer: SocketAddr,
    pkt_seq: &AtomicU32,
    shape_id: u32,
    cw: u32,
    ch: u32,
    hx: u32,
    hy: u32,
    rgba: &[u8],
) {
    const CHUNK_SIZE: usize = 1024;
    let chunk_count = rgba.len().div_ceil(CHUNK_SIZE).max(1) as u16;
    for idx in 0..chunk_count {
        let start_off = (idx as usize) * CHUNK_SIZE;
        let end_off = (start_off + CHUNK_SIZE).min(rgba.len());
        let mut pkt = Vec::with_capacity(16 + (end_off - start_off));
        pkt.extend_from_slice(&shape_id.to_le_bytes());
        pkt.extend_from_slice(&(cw as u16).to_le_bytes());
        pkt.extend_from_slice(&(ch as u16).to_le_bytes());
        pkt.extend_from_slice(&(hx as u16).to_le_bytes());
        pkt.extend_from_slice(&(hy as u16).to_le_bytes());
        pkt.extend_from_slice(&idx.to_le_bytes());
        pkt.extend_from_slice(&chunk_count.to_le_bytes());
        pkt.extend_from_slice(&rgba[start_off..end_off]);
        let seq = pkt_seq.fetch_add(1, Ordering::Relaxed);
        if let Ok(ct) = cipher.encrypt_with_nonce(seq as u64, &pkt) {
            let wire = encode_packet(&PacketHeader::new(PacketType::CursorShape, session_id, seq), &ct);
            let _ = sock.send_to(&wire, peer).await;
        }
    }
}

pub(crate) struct SessionStats {
    pub timer: Instant,
    pub frames: u64,
    pub enc_us: u128,
    pub acq_us: u128,
    pub capture_none: u64,
    pub enc_zero: u64,
    pub first_capture_logged: bool,
    pub first_encoded_logged: bool,
}

impl SessionStats {
    pub(crate) fn new() -> Self {
        Self {
            timer: Instant::now(),
            frames: 0,
            enc_us: 0,
            acq_us: 0,
            capture_none: 0,
            enc_zero: 0,
            first_capture_logged: false,
            first_encoded_logged: false,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn report_and_reset(
        &mut self,
        session_id: u32,
        peer: SocketAddr,
        stat_bytes: &AtomicU64,
        stat_net_us: &AtomicU64,
        latest_rtt_us: &AtomicU32,
        latest_loss_ppm: &AtomicU32,
        sink: &HostEventSink,
    ) {
        let rtt_ms = latest_rtt_us.load(Ordering::Relaxed) / 1_000;
        let loss_ppm = latest_loss_ppm.load(Ordering::Relaxed);
        if self.frames > 0 {
            let bytes_sent = stat_bytes.swap(0, Ordering::Relaxed);
            let net_us = stat_net_us.swap(0, Ordering::Relaxed);
            let secs = self.timer.elapsed().as_secs_f32().max(0.001);
            let fps = self.frames as f32 / secs;
            let bitrate_kbps = ((bytes_sent as f32 * 8.0) / (secs * 1_000.0)) as u32;
            let mbps = bitrate_kbps as f32 / 1_000.0;
            let enc_ms = (self.enc_us as f32 / self.frames as f32) / 1000.0;
            let acq_ms = (self.acq_us as f32 / self.frames as f32) / 1000.0;
            let net_ms = (net_us as f32 / self.frames as f32) / 1000.0;
            info!("Host perf (direct P2P -> {peer}): fps={fps:.1}, bitrate={mbps:.2} Mbps, acq_avg={acq_ms:.2} ms, enc_avg={enc_ms:.2} ms, fec+net_avg={net_ms:.2} ms, dxgi_none={}, enc_zero={}", self.capture_none, self.enc_zero);
            sink(HostEvent::SessionStats { session_id, fps, bitrate_kbps, rtt_ms, loss_ppm });
        } else {
            stat_bytes.store(0, Ordering::Relaxed);
            stat_net_us.store(0, Ordering::Relaxed);
            info!("Host idle (0 frames sent in 2s): dxgi_none={}, enc_zero={}", self.capture_none, self.enc_zero);
            sink(HostEvent::SessionStats { session_id, fps: 0.0, bitrate_kbps: 0, rtt_ms, loss_ppm });
        }
        self.timer = Instant::now();
        self.frames = 0;
        self.enc_us = 0;
        self.acq_us = 0;
        self.capture_none = 0;
        self.enc_zero = 0;
    }
}
