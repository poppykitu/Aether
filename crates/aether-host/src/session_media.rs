use crate::abr::AbrController;
use crate::permissions::PermissionGate;
use super::session_handshake::EstablishedSession;
use crate::win_backend::WinInputSink;
use crate::HostInputSink;
use aether_proto::{
    compute_parity_shards, encode_packet, ControlMessage, FecEncoder, FeedbackPacket, InputEvent,
    OpusAudioDecoder, OpusAudioEncoder, PacketHeader, PacketType, ReliableControlChannel,
    TransportCipher,
};
use aether_win_native::{clipboard_set_text, AudioLoopback, AudioPlayer, VideoEncoder};
use std::net::SocketAddr;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tracing::{info, warn};

pub(crate) const MAX_SHARD_BYTES: usize = 1300;
pub(crate) const MAX_DATA_SHARDS: usize = 180;
pub(crate) const MAX_CHUNK_PAYLOAD: usize = MAX_DATA_SHARDS * MAX_SHARD_BYTES - 4;

fn ensure_mic_sink(
    mic_sink: &mut Option<AudioPlayer>,
    mic_missing_warned: &mut bool,
    mic_render_device: &str,
    sr: u32,
    ch: u16,
) {
    if mic_sink.is_some() {
        return;
    }
    match AudioPlayer::new_for_virtual_mic(sr, ch, mic_render_device) {
        Some((player, dev_name)) => {
            info!("Android mic routed to virtual render device: '{dev_name}' ({sr}Hz/{ch}ch)");
            *mic_sink = Some(player);
            *mic_missing_warned = false;
        }
        None if !*mic_missing_warned => {
            *mic_missing_warned = true;
            warn!("No virtual audio cable found (install VB-CABLE from https://vb-audio.com/Cable/ to enable Android virtual mic); skipping speaker bleed");
        }
        None => {}
    }
}

#[derive(serde::Deserialize)]
struct DisplaySwitchCmd {
    switch_display: i32,
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn handle_client_packet(
    sock: &UdpSocket,
    sess: &EstablishedSession,
    gate: &PermissionGate,
    input_sink: &WinInputSink,
    hdr: PacketHeader,
    payload: &[u8],
    mic_decoder: &mut Option<OpusAudioDecoder>,
    mic_sink: &mut Option<AudioPlayer>,
    mic_missing_warned: &mut bool,
    mic_render_device: &str,
    mic_pcm: &mut [i16],
    ctrl_chan: &mut ReliableControlChannel,
    latest_loss_ppm: &AtomicU32,
    latest_rtt_us: &AtomicU32,
    latest_video_proc_us: &AtomicU32,
    force_idr_pending: &mut bool,
    last_forced_idr: &Instant,
    abr: &mut AbrController,
    encoder: &mut Option<VideoEncoder>,
    pending_display_switch: &mut Option<i32>,
) {
    match hdr.packet_type {
        PacketType::MicFrame if gate.allow_mic() => {
            if let Ok(pt) = sess.cipher.decrypt_with_nonce(hdr.sequence as u64, payload) {
                if pt.len() >= 6 && &pt[0..2] == b"P1" {
                    let sr = u16::from_le_bytes([pt[2], pt[3]]) as u32;
                    let ch = pt[4].clamp(1, 2) as u16;
                    let raw = &pt[6..];
                    let sample_count = raw.len() / 2;
                    if sample_count > 0 && sr >= 8_000 {
                        let samples: Vec<i16> = raw.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
                        ensure_mic_sink(mic_sink, mic_missing_warned, mic_render_device, sr, ch);
                        if let Some(ref mut sink) = mic_sink {
                            sink.write_i16(&samples);
                        }
                    }
                } else if let Some(ref mut dec) = mic_decoder {
                    if let Ok(frames) = dec.decode(&pt, mic_pcm, false) {
                        ensure_mic_sink(mic_sink, mic_missing_warned, mic_render_device, 48_000, 2);
                        if let Some(ref mut sink) = mic_sink {
                            sink.write_i16(&mic_pcm[..frames * 2]);
                        }
                    }
                }
            }
        }
        PacketType::ControlReliable => {
            if let Ok(pt) = sess.cipher.decrypt_with_nonce(hdr.sequence as u64, payload) {
                if let Ok(ack_seq) = ctrl_chan.on_receive(hdr.sequence, &pt) {
                    let ack = encode_packet(&PacketHeader::new(PacketType::ControlAck, sess.session_id, ack_seq), &[]);
                    let _ = sock.send_to(&ack, sess.peer).await;
                }
                while let Some(cmsg) = ctrl_chan.pop_ready() {
                    if gate.allow_control(&cmsg) {
                        if let ControlMessage::ClipboardText { text } = cmsg {
                            clipboard_set_text(&text);
                            info!("Clipboard sync applied ({} chars)", text.len());
                        }
                    }
                }
            }
        }
        PacketType::Feedback => {
            if let Ok(pt) = sess.cipher.decrypt_with_nonce(hdr.sequence as u64, payload) {
                if let Ok(cmd) = serde_json::from_slice::<DisplaySwitchCmd>(&pt) {
                    *pending_display_switch = Some(cmd.switch_display);
                    info!("Queued instant in-session display switch -> {}", cmd.switch_display);
                    return;
                }
                if let Ok(fb) = serde_json::from_slice::<FeedbackPacket>(&pt) {
                    latest_loss_ppm.store(fb.loss_rate_ppm, Ordering::Relaxed);
                    latest_rtt_us.store(fb.rtt_us, Ordering::Relaxed);
                    if fb.loss_rate_ppm >= 1_000 && last_forced_idr.elapsed() >= Duration::from_millis(1_000) {
                        *force_idr_pending = true;
                        info!("RFI: forcing IDR keyframe (client loss_ppm={}, last_good={})", fb.loss_rate_ppm, fb.last_good_frame_id);
                    }
                    if let Some(new_kbps) = abr.on_feedback(&fb) {
                        if let Some(ref mut enc) = encoder {
                            enc.set_bitrate(new_kbps);
                        }
                        info!("ABR adjusted target bitrate -> {new_kbps} kbps (loss_ppm={}, rtt_us={})", fb.loss_rate_ppm, fb.rtt_us);
                    }
                }
            }
        }
        PacketType::InputState => {
            if let Ok(pt) = sess.cipher.decrypt_with_nonce(hdr.sequence as u64, payload) {
                if let Ok(ev) = serde_json::from_slice::<InputEvent>(&pt) {
                    if gate.allow_input(&ev) {
                        let _ = input_sink.inject_input(ev);
                    }
                }
            }
        }
        PacketType::Ping => {
            let proc_us = latest_video_proc_us.load(Ordering::Relaxed);
            let pong = encode_packet(&PacketHeader::new(PacketType::Pong, sess.session_id, hdr.sequence), &proc_us.to_le_bytes());
            let _ = sock.send_to(&pong, sess.peer).await;
        }
        _ => {}
    }
}

pub(crate) fn spawn_audio_task(
    sock: Arc<UdpSocket>,
    cipher: Arc<TransportCipher>,
    pkt_seq: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    session_id: u32,
    peer: SocketAddr,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let Some(mut loopback) = AudioLoopback::new() else {
            warn!("WASAPI loopback unavailable");
            return;
        };
        let Ok(opus_enc) = OpusAudioEncoder::new(128_000) else {
            warn!("Opus encoder init failed");
            return;
        };
        let src_rate = loopback.sample_rate().max(8_000);
        let target_rate: u32 = 48_000;
        let mut pcm = vec![0i16; 2048 * 2];
        let mut pcm_carry: Vec<i16> = Vec::with_capacity(4096);
        let mut opus_buf = [0u8; 512];
        while !stop.load(Ordering::Relaxed) {
            let mut read_any = false;
            loop {
                let frames = loopback.read_i16(&mut pcm);
                if frames <= 0 {
                    break;
                }
                read_any = true;
                let in_frames = frames as usize;
                if src_rate == target_rate {
                    pcm_carry.extend_from_slice(&pcm[..in_frames * 2]);
                } else {
                    let out_frames = ((in_frames as u64 * target_rate as u64) / src_rate as u64).max(1) as usize;
                    for i in 0..out_frames {
                        let pos = (i as f64) * (in_frames as f64) / (out_frames as f64);
                        let idx0 = (pos.floor() as usize).min(in_frames - 1);
                        let idx1 = (idx0 + 1).min(in_frames - 1);
                        let frac = pos - idx0 as f64;
                        let l = pcm[idx0 * 2] as f64 * (1.0 - frac) + pcm[idx1 * 2] as f64 * frac;
                        let r = pcm[idx0 * 2 + 1] as f64 * (1.0 - frac) + pcm[idx1 * 2 + 1] as f64 * frac;
                        pcm_carry.push(l.round().clamp(-32768.0, 32767.0) as i16);
                        pcm_carry.push(r.round().clamp(-32768.0, 32767.0) as i16);
                    }
                }
            }
            const CHUNK_SAMPLES: usize = 240 * 2;
            let mut consumed = 0usize;
            while consumed + CHUNK_SAMPLES <= pcm_carry.len() {
                if let Ok(opus_len) = opus_enc.encode(&pcm_carry[consumed..consumed + CHUNK_SAMPLES], &mut opus_buf) {
                    let mut payload = Vec::with_capacity(4 + opus_len);
                    payload.extend_from_slice(&target_rate.to_le_bytes());
                    payload.extend_from_slice(&opus_buf[..opus_len]);
                    let seq = pkt_seq.fetch_add(1, Ordering::Relaxed);
                    if let Ok(ct) = cipher.encrypt_with_nonce(seq as u64, &payload) {
                        let pkt = encode_packet(&PacketHeader::new(PacketType::AudioFrame, session_id, seq), &ct);
                        let _ = sock.send_to(&pkt, peer).await;
                    }
                }
                consumed += CHUNK_SAMPLES;
            }
            if consumed > 0 {
                pcm_carry.drain(..consumed);
            }
            if !read_any {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        }
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_video_tx_task(
    sock: Arc<UdpSocket>,
    cipher: Arc<TransportCipher>,
    pkt_seq: Arc<AtomicU32>,
    stat_bytes: Arc<AtomicU64>,
    stat_net_us: Arc<AtomicU64>,
    loss_ppm_a: Arc<AtomicU32>,
    session_id: u32,
    peer: SocketAddr,
    mut video_rx: mpsc::Receiver<(u32, bool, Vec<u8>)>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        while let Some((fseq, is_idr, frame_bytes)) = video_rx.recv().await {
            let net_t0 = Instant::now();
            let loss_ppm = loss_ppm_a.load(Ordering::Relaxed);
            let num_chunks = frame_bytes.len().div_ceil(MAX_CHUNK_PAYLOAD).clamp(1, 255);
            for (chunk_idx, chunk_slice) in frame_bytes.chunks(MAX_CHUNK_PAYLOAD).enumerate() {
                let data_shards = (chunk_slice.len() + 4).div_ceil(MAX_SHARD_BYTES).clamp(1, MAX_DATA_SHARDS);
                let parity_shards = compute_parity_shards(data_shards, loss_ppm, is_idr);
                let Ok(fec) = FecEncoder::new(data_shards, parity_shards) else {
                    continue;
                };
                let Ok(shards) = fec.encode_frame(chunk_slice) else {
                    continue;
                };
                for (shard_idx, shard) in shards.into_iter().enumerate() {
                    let mut frame_pkt = Vec::with_capacity(9 + shard.len());
                    frame_pkt.extend_from_slice(&fseq.to_be_bytes());
                    frame_pkt.push(chunk_idx as u8);
                    frame_pkt.push(num_chunks as u8);
                    frame_pkt.push(shard_idx as u8);
                    frame_pkt.push(data_shards as u8);
                    frame_pkt.push(parity_shards as u8);
                    frame_pkt.extend_from_slice(&shard);
                    let seq = pkt_seq.fetch_add(1, Ordering::Relaxed);
                    if let Ok(ct) = cipher.encrypt_with_nonce(seq as u64, &frame_pkt) {
                        let pkt = encode_packet(&PacketHeader::new(PacketType::VideoShard, session_id, seq), &ct);
                        stat_bytes.fetch_add(pkt.len() as u64, Ordering::Relaxed);
                        if let Err(e) = sock.try_send_to(&pkt, peer) {
                            if e.kind() == std::io::ErrorKind::WouldBlock {
                                let _ = sock.send_to(&pkt, peer).await;
                            }
                        }
                    }
                }
            }
            stat_net_us.fetch_add(net_t0.elapsed().as_micros() as u64, Ordering::Relaxed);
        }
    })
}
