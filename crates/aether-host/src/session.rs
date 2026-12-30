use crate::abr::AbrController;
use crate::capture::{acquire_with_recovery, AcquireOutcome, RecoveryPolicy};
use crate::ipc::HostEventSink;
use crate::permissions::PermissionGate;
use crate::win_backend::{WinInputSink, WinVirtualDisplay};
use crate::{HostInputSink, VirtualDisplayDriver};
use aether_nat::stun::is_stun_binding_response;
use aether_proto::{
    encode_packet, EndReason, HostConfig, HostEvent, InputEvent, OpusAudioDecoder, PacketHeader,
    PacketType, ReliableControlChannel, Route, VideoCodec,
};
use aether_win_native::{AetherCodec, AetherDisplaySpec, AudioPlayer, InputInjector, TabletModeGuard, VideoEncoder};
use std::net::SocketAddr;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    Arc, RwLock,
};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::sync::{broadcast, mpsc};
use tracing::{info, warn};

#[path = "session_capture.rs"]
mod session_capture;
#[path = "session_handshake.rs"]
mod session_handshake;
#[path = "session_media.rs"]
mod session_media;

use session_capture::{send_cursor_shape_chunks, DxgiCaptureSource, SessionStats};
pub use session_handshake::{perform_host_handshake, EstablishedSession, HandshakeOutcome};
use session_media::{handle_client_packet, spawn_audio_task, spawn_video_tx_task, MAX_CHUNK_PAYLOAD};

#[allow(clippy::too_many_arguments)]
pub async fn run_session(
    sock: Arc<UdpSocket>,
    injector: Arc<InputInjector>,
    sess: EstablishedSession,
    stun_bcast_tx: &broadcast::Sender<Vec<u8>>,
    disconnect_session_id: &AtomicU32,
    active_session_id: &AtomicU32,
    shutdown_flag: &AtomicBool,
    host_config: &RwLock<HostConfig>,
    sink: &HostEventSink,
    _buf: &mut [u8],
) -> Option<(Vec<u8>, SocketAddr)> {
    let cfg_snapshot = host_config.read().map(|c| c.clone()).unwrap_or_default();
    let gate = PermissionGate::new(sess.permissions);
    let input_sink = WinInputSink::new(Arc::clone(&injector));
    let vdd = WinVirtualDisplay::new();

    let fallback_output_idx = sess
        .client_caps
        .display_index
        .unwrap_or(cfg_snapshot.stream_settings.output_index);
    let (output_idx, vdd_attached) = if sess.client_caps.use_vdd {
        let vdd_spec = AetherDisplaySpec {
            width: sess.client_caps.max_width.clamp(640, 3840),
            height: sess.client_caps.max_height.clamp(480, 2160),
            refresh_num: sess.client_caps.max_fps.clamp(30, 240),
            refresh_den: 1,
            hdr: sess.client_caps.supports_hdr,
        };
        match vdd.attach_spec(&vdd_spec, &injector) {
            Some(idx) => (idx, true),
            None => (fallback_output_idx, false),
        }
    } else {
        injector.reset_display_rect();
        info!(
            "Client disabled VDD (use_vdd=false); using display {fallback_output_idx} (client_req={:?}, host_default={})",
            sess.client_caps.display_index, cfg_snapshot.stream_settings.output_index
        );
        (fallback_output_idx, false)
    };

    let mut monitors_blanked = false;
    if vdd_attached && cfg_snapshot.stream_settings.privacy_blank_monitors {
        match vdd.set_physical_monitors_enabled(false) {
            Ok(()) => {
                monitors_blanked = true;
                info!("Privacy mode enabled: physical monitors blanked while VDD is active");
            }
            Err(e) => warn!("Privacy mode failed to blank physical monitors: {e}"),
        }
    }
    let _tablet_mode_guard = if cfg_snapshot.stream_settings.auto_tablet_mode {
        let guard = TabletModeGuard::acquire();
        if guard.is_active() {
            info!("Auto Tablet Mode enabled (registry backup saved; will restore on disconnect)");
        }
        Some(guard)
    } else {
        None
    };

    let Some(mut capture) = DxgiCaptureSource::new(output_idx) else {
        if monitors_blanked {
            let _ = vdd.set_physical_monitors_enabled(true);
        }
        warn!("DXGI Desktop Duplication unavailable (output_idx={output_idx})");
        return None;
    };
    if !vdd_attached {
        if let Some((l, t, r, b)) = capture.desktop_rect() {
            injector.set_display_rect(l, t, r, b);
            info!("Mouse absolute rect mapped to captured display {output_idx}: ({l},{t}) -> ({r},{b})");
        }
    }
    active_session_id.store(sess.session_id, Ordering::SeqCst);
    info!("DXGI capture initialized on output_idx={output_idx}");
    sink(HostEvent::SessionStarted {
        session_id: sess.session_id,
        peer: sess.peer.to_string(),
        route: Route::P2p,
        codec: sess.negotiated.codec,
    });

    let pkt_seq = Arc::new(AtomicU32::new(1));
    let audio_stop = Arc::new(AtomicBool::new(false));
    let audio_task = if cfg_snapshot.stream_settings.audio_enabled {
        Some(spawn_audio_task(Arc::clone(&sock), Arc::clone(&sess.cipher), Arc::clone(&pkt_seq), Arc::clone(&audio_stop), sess.session_id, sess.peer))
    } else {
        info!("Host audio loopback disabled by StreamSettings");
        None
    };

    let stat_bytes_atomic = Arc::new(AtomicU64::new(0));
    let stat_net_us_atomic = Arc::new(AtomicU64::new(0));
    let latest_loss_ppm = Arc::new(AtomicU32::new(0));
    let latest_rtt_us = Arc::new(AtomicU32::new(0));
    let latest_video_proc_us = Arc::new(AtomicU32::new(0));
    let (video_tx, video_rx) = mpsc::channel::<(u32, bool, Vec<u8>)>(8);
    let video_tx_task = spawn_video_tx_task(
        Arc::clone(&sock), Arc::clone(&sess.cipher), Arc::clone(&pkt_seq),
        Arc::clone(&stat_bytes_atomic), Arc::clone(&stat_net_us_atomic), Arc::clone(&latest_loss_ppm),
        sess.session_id, sess.peer, video_rx,
    );

    let aether_codec = match sess.negotiated.codec {
        VideoCodec::Av1 => AetherCodec::Av1,
        VideoCodec::Hevc => AetherCodec::Hevc,
        VideoCodec::H264 => AetherCodec::H264,
    };
    let target_fps = sess.client_caps.max_fps.clamp(30, 240);
    let frame_period = Duration::from_micros(1_000_000 / target_fps as u64);
    let effective_max_kbps = cfg_snapshot.stream_settings.max_bitrate_kbps
        .map(|cap| cap.clamp(2_000, 150_000).min(sess.negotiated.max_bitrate_kbps))
        .unwrap_or(sess.negotiated.max_bitrate_kbps);
    let effective_min_kbps = cfg_snapshot.stream_settings.min_bitrate_kbps.unwrap_or(1_000).clamp(500, effective_max_kbps);
    let initial_kbps = sess.negotiated.initial_bitrate_kbps.clamp(effective_min_kbps, effective_max_kbps);

    let mut encoder: Option<VideoEncoder> = None;
    let mut encoder_device_key: Option<(usize, u32, u32)> = None;
    let mut encoded_buf = vec![0u8; 2 * 1024 * 1024];
    let mut frame_seq = 1u32;
    let start = Instant::now();
    let mut next_frame_deadline = start;
    let last_client_rx_ms = Arc::new(AtomicU64::new(0));
    let mut last_encoded_instant = start;
    let mut last_cursor_gen = 0u64;

    let rx_stop = Arc::new(AtomicBool::new(false));
    let (rx_tx, mut rx_rx) = mpsc::channel::<(Vec<u8>, SocketAddr)>(64);
    let rx_task = spawn_rx_task(
        Arc::clone(&sock), Arc::clone(&rx_stop), stun_bcast_tx.clone(),
        Arc::clone(&latest_video_proc_us), Arc::clone(&last_client_rx_ms), sess.session_id, start, rx_tx,
    );

    let mut abr = AbrController::new(initial_kbps, effective_min_kbps, effective_max_kbps);
    let mut ctrl_chan = ReliableControlChannel::new(Duration::from_millis(150));
    let mut mic_decoder = OpusAudioDecoder::new().ok();
    let mut mic_sink: Option<AudioPlayer> = None;
    let mut mic_missing_warned = false;
    let mic_render_device = cfg_snapshot.stream_settings.mic_render_device.clone();
    let mut mic_pcm = vec![0i16; 480 * 2];
    let mut force_idr_pending = false;
    let mut last_forced_idr = Instant::now();
    let mut reconnect_pkt: Option<(Vec<u8>, SocketAddr)> = None;
    let mut stats = SessionStats::new();
    let end_reason;

    'session: loop {
        if shutdown_flag.load(Ordering::Relaxed) || disconnect_session_id.load(Ordering::SeqCst) == sess.session_id {
            disconnect_session_id.store(0, Ordering::SeqCst);
            info!("Host requested disconnect for session={}", sess.session_id);
            end_reason = EndReason::HostDisconnected;
            break 'session;
        }
        while let Ok((pkt, src_addr)) = rx_rx.try_recv() {
            let Ok((ihdr, ipayload)) = PacketHeader::decode(&pkt) else { continue; };
            if ihdr.packet_type == PacketType::HandshakeInit {
                let reject_busy = host_config.read().map(|c| c.reject_when_busy).unwrap_or(true);
                if reject_busy && src_addr.ip() != sess.peer.ip() {
                    warn!("Ignoring HandshakeInit from {src_addr} while busy with active session={}", sess.session_id);
                    continue;
                }
                info!("New HandshakeInit from {src_addr}; restarting session");
                reconnect_pkt = Some((pkt, src_addr));
                end_reason = EndReason::Preempted;
                break 'session;
            }
            if ihdr.session_id != sess.session_id { continue; }
            if ihdr.packet_type == PacketType::Disconnect {
                info!("Client disconnected cleanly; detaching VDD");
                end_reason = EndReason::ClientDisconnected;
                break 'session;
            }
            handle_client_packet(
                &sock, &sess, &gate, &input_sink, ihdr, ipayload, &mut mic_decoder, &mut mic_sink,
                &mut mic_missing_warned, &mic_render_device, &mut mic_pcm, &mut ctrl_chan,
                &latest_loss_ppm, &latest_rtt_us, &latest_video_proc_us, &mut force_idr_pending,
                &last_forced_idr, &mut abr, &mut encoder,
            ).await;
        }

        if start.elapsed().as_millis() as u64 - last_client_rx_ms.load(Ordering::Relaxed) >= 6_000 {
            info!("Client keepalive timeout (6s); ending session and detaching VDD");
            end_reason = EndReason::Timeout;
            break 'session;
        }

        let acq_timeout_ms = (frame_period.as_millis() as u32 + 2).clamp(6, 18);
        let acq_t0 = Instant::now();
        let acquired = match acquire_frame_step(
            &mut capture, &input_sink, &mut stats, &mut encoder, &mut encoder_device_key,
            &mut force_idr_pending, last_encoded_instant, acq_timeout_ms,
        ).await {
            Ok(opt) => opt,
            Err(e) => {
                warn!("DXGI capture unrecoverable after retries ({e}), ending stream");
                end_reason = EndReason::CaptureError;
                break 'session;
            }
        };

        if let Some((dev, tex, w, h)) = acquired {
            if let Some((cw, ch, hx, hy, rgba)) = capture.take_cursor_shape(&mut last_cursor_gen) {
                send_cursor_shape_chunks(&sock, &sess.cipher, sess.session_id, sess.peer, &pkt_seq, (last_cursor_gen & 0xFFFF_FFFF) as u32, cw, ch, hx, hy, &rgba).await;
            }
            let acq_elapsed_us = acq_t0.elapsed().as_micros();
            stats.acq_us += acq_elapsed_us;
            if !stats.first_capture_logged {
                stats.first_capture_logged = true;
                info!("First DXGI frame captured: {w}x{h}");
            }
            if encoder_device_key != Some((dev as usize, w, h)) {
                encoder = None;
                encoder_device_key = Some((dev as usize, w, h));
            }
            if encoder.is_none() {
                let scale_pct = sess.client_caps.encode_scale_pct.unwrap_or(100).clamp(50, 100);
                let enc_w = if scale_pct < 100 { ((w * scale_pct) / 100).clamp(320, w) & !1 } else { w };
                let enc_h = if scale_pct < 100 { ((h * scale_pct) / 100).clamp(240, h) & !1 } else { h };
                encoder = unsafe { VideoEncoder::new_scaled(dev, w, h, enc_w, enc_h, target_fps, initial_kbps, aether_codec, false) };
                if encoder.is_none() {
                    warn!("Failed to initialize hardware encoder for {w}x{h} -> {enc_w}x{enc_h}");
                    capture.release_frame();
                    end_reason = EndReason::CaptureError;
                    break 'session;
                }
                info!("Hardware encoder initialized: capture={w}x{h} -> encode={enc_w}x{enc_h} ({scale_pct}%)@{target_fps}fps ({:?}, {initial_kbps} kbps)", sess.negotiated.codec);
            }
            let now = Instant::now();
            if now + frame_period / 8 < next_frame_deadline && !force_idr_pending && frame_seq > 2 {
                capture.release_frame();
                continue;
            }
            next_frame_deadline = if now > next_frame_deadline + frame_period { now + frame_period } else { next_frame_deadline + frame_period };
            let pts = start.elapsed().as_nanos() as i64 / 100;
            let force_idr = frame_seq <= 2 || force_idr_pending;
            let enc_t0 = Instant::now();
            let nbytes = encoder.as_mut().map_or(-1, |enc| unsafe { enc.encode_d3d11(tex, pts, force_idr, &mut encoded_buf) });
            let enc_elapsed = enc_t0.elapsed().as_micros();
            capture.release_frame();
            if nbytes > 0 {
                let sample_proc_us = (acq_elapsed_us + enc_elapsed).min(1_000_000) as u32;
                let prev = latest_video_proc_us.load(Ordering::Relaxed);
                latest_video_proc_us.store(if prev == 0 { sample_proc_us } else { ((prev as u64 * 3 + sample_proc_us as u64) / 4) as u32 }, Ordering::Relaxed);
                if force_idr { force_idr_pending = false; last_forced_idr = Instant::now(); }
                last_encoded_instant = Instant::now();
                stats.enc_us += enc_elapsed;
                let frame_slice = &encoded_buf[..nbytes as usize];
                let num_chunks = frame_slice.len().div_ceil(MAX_CHUNK_PAYLOAD).clamp(1, 255);
                if !stats.first_encoded_logged {
                    stats.first_encoded_logged = true;
                    let preview: String = frame_slice.iter().take(12).map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
                    info!("First encoded frame: seq={frame_seq}, bytes={nbytes}, idr={force_idr}, chunks={num_chunks}, head=[{preview}]");
                } else if force_idr {
                    info!("TX IDR keyframe: seq={frame_seq}, bytes={nbytes}, chunks={num_chunks}");
                }
                if video_tx.try_send((frame_seq, force_idr, frame_slice.to_vec())).is_ok() {
                    stats.frames += 1;
                } else {
                    force_idr_pending = true;
                }
                frame_seq = frame_seq.wrapping_add(1);
            } else {
                stats.enc_zero += 1;
            }
        }
        if stats.timer.elapsed() >= Duration::from_secs(2) {
            vdd.ping();
            stats.report_and_reset(sess.session_id, sess.peer, &stat_bytes_atomic, &stat_net_us_atomic, &latest_rtt_us, &latest_loss_ppm, sink);
        }
    }

    active_session_id.store(0, Ordering::SeqCst);
    rx_stop.store(true, Ordering::Relaxed);
    let _ = rx_task.await;
    drop(video_tx);
    let _ = video_tx_task.await;
    audio_stop.store(true, Ordering::Relaxed);
    if let Some(task) = audio_task { let _ = task.await; }
    drop(encoder);
    if monitors_blanked {
        let _ = vdd.set_physical_monitors_enabled(true);
        info!("Privacy mode: physical monitors restored");
    }
    drop(vdd);
    sink(HostEvent::SessionEnded { session_id: sess.session_id, reason: end_reason });
    reconnect_pkt
}

#[allow(clippy::too_many_arguments)]
fn spawn_rx_task(
    rx_sock: Arc<UdpSocket>,
    rx_stop_flag: Arc<AtomicBool>,
    rx_stun_tx: broadcast::Sender<Vec<u8>>,
    rx_video_proc_us: Arc<AtomicU32>,
    rx_last_ms: Arc<AtomicU64>,
    rx_session_id: u32,
    start: Instant,
    rx_tx: mpsc::Sender<(Vec<u8>, SocketAddr)>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut rbuf = vec![0u8; 65536];
        while !rx_stop_flag.load(Ordering::Relaxed) {
            let Ok(Ok((ilen, src_addr))) = tokio::time::timeout(Duration::from_millis(50), rx_sock.recv_from(&mut rbuf)).await else { continue; };
            if is_stun_binding_response(&rbuf[..ilen]) {
                let _ = rx_stun_tx.send(rbuf[..ilen].to_vec());
                continue;
            }
            if let Ok((ihdr, _)) = PacketHeader::decode(&rbuf[..ilen]) {
                if ihdr.session_id == rx_session_id {
                    rx_last_ms.store(start.elapsed().as_millis() as u64, Ordering::Relaxed);
                    if ihdr.packet_type == PacketType::Ping {
                        let proc_us = rx_video_proc_us.load(Ordering::Relaxed);
                        let pong = encode_packet(&PacketHeader::new(PacketType::Pong, rx_session_id, ihdr.sequence), &proc_us.to_le_bytes());
                        let _ = rx_sock.send_to(&pong, src_addr).await;
                        continue;
                    }
                }
            }
            let _ = rx_tx.try_send((rbuf[..ilen].to_vec(), src_addr));
        }
    })
}

#[allow(clippy::too_many_arguments)]
async fn acquire_frame_step(
    capture: &mut DxgiCaptureSource,
    input_sink: &WinInputSink,
    stats: &mut SessionStats,
    encoder: &mut Option<VideoEncoder>,
    encoder_device_key: &mut Option<(usize, u32, u32)>,
    force_idr_pending: &mut bool,
    last_encoded_instant: Instant,
    acq_timeout_ms: u32,
) -> Result<Option<(*mut std::ffi::c_void, *mut std::ffi::c_void, u32, u32)>, String> {
    match capture.acquire_frame(acq_timeout_ms) {
        Ok(Some(frame)) => Ok(Some(frame)),
        Ok(None) => {
            stats.capture_none += 1;
            if !stats.first_capture_logged && stats.capture_none >= 10 && stats.capture_none % 30 == 10 {
                let _ = input_sink.inject_input(InputEvent::MouseMoveRelative { dx: 0, dy: 0 });
            }
            Ok(if *force_idr_pending || last_encoded_instant.elapsed() >= Duration::from_millis(200) { capture.repeat_last_frame() } else { None })
        }
        Err(_) => {
            *force_idr_pending = true;
            let rebound = capture.try_rebind();
            if !rebound { *encoder = None; *encoder_device_key = None; }
            let outcome = if rebound {
                match capture.acquire_frame(acq_timeout_ms) {
                    Ok(Some(f)) => AcquireOutcome::RecoveredFrame(f),
                    Ok(None) => AcquireOutcome::RecoveredIdle,
                    Err(_) => {
                        *encoder = None; *encoder_device_key = None;
                        acquire_with_recovery(capture, acq_timeout_ms, RecoveryPolicy::default()).await
                    }
                }
            } else {
                acquire_with_recovery(capture, acq_timeout_ms, RecoveryPolicy::default()).await
            };
            match outcome {
                AcquireOutcome::Frame(f) | AcquireOutcome::RecoveredFrame(f) => Ok(Some(f)),
                AcquireOutcome::Timeout | AcquireOutcome::RecoveredIdle => { stats.capture_none += 1; Ok(capture.repeat_last_frame()) }
                AcquireOutcome::Fatal(e) => Err(e),
            }
        }
    }
}
