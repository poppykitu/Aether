use crate::abr::AbrController;
use crate::capture::{acquire_with_recovery, AcquireOutcome, CaptureSource, RecoveryPolicy};
use crate::ipc::HostEventSink;
use crate::permissions::PermissionGate;
use crate::prewarm::{PrewarmCoordinator, PrewarmSpec};
use crate::security::{LanPinGate, PinVerifyResult};
use crate::signaling::{PendingAuthMap, PendingSessionAuth};
use crate::win_backend::{WinInputSink, WinVirtualDisplay};
use crate::{HostInputSink, VirtualDisplayDriver};
use aether_nat::stun::is_stun_binding_response;
use aether_proto::{
    compute_parity_shards, encode_packet, extract_pin_from_ready_tag, negotiate_stream_config,
    recommended_max_bitrate_kbps, AetherKeypair, ClientPermissions, ControlMessage,
    DecoderCapabilities, DisplayInfo, EndReason, FecEncoder, FeedbackPacket, HandshakeSession,
    HostConfig, HostEvent, InputEvent, NegotiatedStreamConfig, OpusAudioDecoder, OpusAudioEncoder,
    PacketHeader, PacketType, ReliableControlChannel, Route, TransportCipher, VideoCodec,
};
use aether_win_native::{
    clipboard_set_text, list_displays_json, set_display_enabled, AetherCodec, AudioLoopback,
    AudioPlayer, DxgiCapture, InputInjector, TabletModeGuard, VideoEncoder,
};
use std::net::SocketAddr;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    Arc, Mutex, RwLock,
};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::sync::{broadcast, mpsc};
use tracing::{info, warn};

const MAX_SHARD_BYTES: usize = 1300;
const MAX_DATA_SHARDS: usize = 180;
const MAX_CHUNK_PAYLOAD: usize = MAX_DATA_SHARDS * MAX_SHARD_BYTES - 4;

pub struct EstablishedSession {
    pub session_id: u32,
    pub from_device_id: String,
    pub peer: SocketAddr,
    pub cipher: Arc<TransportCipher>,
    pub client_caps: DecoderCapabilities,
    pub negotiated: NegotiatedStreamConfig,
    pub permissions: ClientPermissions,
}

pub enum HandshakeOutcome {
    Established(EstablishedSession),
    Preempted(Vec<u8>, SocketAddr),
    Failed,
}

#[allow(clippy::too_many_arguments)]
pub async fn perform_host_handshake(
    sock: &UdpSocket,
    host_kp: &AetherKeypair,
    session_id: u32,
    peer: SocketAddr,
    init_payload: &[u8],
    pending_auths: &PendingAuthMap,
    lan_pin_gate: &Mutex<LanPinGate>,
    buf: &mut [u8],
) -> anyhow::Result<HandshakeOutcome> {
    let mut hs = HandshakeSession::new_responder(host_kp)?;
    let caps_bytes = match hs.read_message(init_payload) {
        Ok(b) => b,
        Err(e) => {
            warn!("HandshakeInit Noise read_message failed from {peer}: {e}");
            return Ok(HandshakeOutcome::Failed);
        }
    };
    let client_caps: DecoderCapabilities = match serde_json::from_slice(&caps_bytes) {
        Ok(c) => c,
        Err(e) => {
            warn!("HandshakeInit caps JSON parse failed from {peer}: {e}");
            return Ok(HandshakeOutcome::Failed);
        }
    };
    info!("Client DecoderCapabilities: {client_caps:?}");

    let host_codecs = detect_host_codecs();
    info!("Host supported HW codecs: {host_codecs:?}");
    let selected_codec = [VideoCodec::Av1, VideoCodec::Hevc, VideoCodec::H264]
        .into_iter()
        .find(|c| client_caps.hw_codecs.contains(c) && host_codecs.contains(c))
        .unwrap_or(VideoCodec::H264);
    let recommended_kbps = recommended_max_bitrate_kbps(
        selected_codec,
        client_caps.max_width.clamp(1280, 3840),
        client_caps.max_height.clamp(720, 2160),
        client_caps.max_fps.clamp(30, 240),
    );
    let max_kbps = client_caps
        .max_bitrate_kbps
        .map(|kbps| kbps.clamp(2_000, 150_000))
        .unwrap_or(recommended_kbps);
    let negotiated = negotiate_stream_config(&client_caps, &host_codecs, true, false, max_kbps);
    info!("Negotiated stream config: {negotiated:?}");

    let m2 = hs.write_message(&serde_json::to_vec(&negotiated)?)?;
    let resp = encode_packet(
        &PacketHeader::new(PacketType::HandshakeResp, session_id, 1),
        &m2,
    );
    sock.send_to(&resp, peer).await?;
    info!(
        "Sent HandshakeResp ({}B) to {peer}, waiting for HandshakeFin...",
        resp.len()
    );

    let hs_deadline = Instant::now() + Duration::from_secs(5);
    let mut dup_init_count = 0u32;
    let fin_payload = loop {
        let rem = hs_deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            warn!("HandshakeFin timeout from {peer} (session={session_id}, dup_inits={dup_init_count})");
            return Ok(HandshakeOutcome::Failed);
        }
        let Ok(Ok((len3, peer3))) = tokio::time::timeout(rem, sock.recv_from(buf)).await else {
            warn!("HandshakeFin timeout from {peer} (session={session_id}, dup_inits={dup_init_count})");
            return Ok(HandshakeOutcome::Failed);
        };
        let Ok((hdr3, payload3)) = PacketHeader::decode(&buf[..len3]) else {
            continue;
        };
        if hdr3.packet_type == PacketType::Ping {
            let pong = encode_packet(
                &PacketHeader::new(PacketType::Pong, hdr3.session_id, hdr3.sequence),
                b"ICE",
            );
            let _ = sock.send_to(&pong, peer3).await;
            continue;
        }
        if hdr3.packet_type == PacketType::Pong {
            continue;
        }
        if hdr3.packet_type == PacketType::HandshakeInit {
            if peer3 == peer && hdr3.session_id == session_id {
                dup_init_count += 1;
                if dup_init_count <= 3 || dup_init_count.is_multiple_of(10) {
                    info!("Duplicate HandshakeInit #{dup_init_count} from {peer}; resending HandshakeResp");
                    let _ = sock.send_to(&resp, peer).await;
                }
                continue;
            }
            info!(
                "New HandshakeInit from {peer3} (session={}) preempting pending handshake",
                hdr3.session_id
            );
            return Ok(HandshakeOutcome::Preempted(buf[..len3].to_vec(), peer3));
        }
        if peer3 == peer
            && hdr3.session_id == session_id
            && hdr3.packet_type == PacketType::HandshakeFin
        {
            break payload3.to_vec();
        }
    };

    let fin_decrypted = match hs.read_message(&fin_payload) {
        Ok(bytes) => bytes,
        Err(e) => {
            warn!("HandshakeFin Noise read_message failed from {peer}: {e}");
            return Ok(HandshakeOutcome::Failed);
        }
    };
    let (cipher, remote_static) = hs.into_transport()?;

    let auth = pending_auths
        .lock()
        .ok()
        .and_then(|mut map| map.remove(&session_id));
    let (permissions, from_device_id) = match auth {
        Some(PendingSessionAuth {
            from_device_id,
            permissions,
            expected_pubkey,
        }) => {
            if let Some(expected) = expected_pubkey {
                if remote_static != expected {
                    warn!(
                        "Rejecting session={session_id} from {peer}: Noise_XX static key mismatch"
                    );
                    return Ok(HandshakeOutcome::Failed);
                }
            }
            (permissions, from_device_id)
        }
        None => {
            let provided_pin = extract_pin_from_ready_tag(&fin_decrypted);
            let verdict = lan_pin_gate
                .lock()
                .map(|mut g| g.verify(peer.ip(), provided_pin, Instant::now()))
                .unwrap_or(PinVerifyResult::Disabled);
            match verdict {
                PinVerifyResult::Allowed => {
                    info!("Direct LAN PIN verified for {peer}: granting VIEW_STREAM");
                    (ClientPermissions::VIEW_STREAM, String::new())
                }
                PinVerifyResult::Disabled => {
                    warn!("Rejecting direct LAN connection from {peer}: direct LAN disabled");
                    return Ok(HandshakeOutcome::Failed);
                }
                PinVerifyResult::WrongPin { remaining_attempts } => {
                    warn!(
                        "Rejecting direct LAN connection from {peer}: wrong PIN ({remaining_attempts} attempts left)"
                    );
                    return Ok(HandshakeOutcome::Failed);
                }
                PinVerifyResult::LockedOut { retry_after_secs } => {
                    warn!(
                        "Rejecting direct LAN connection from {peer}: locked out for {retry_after_secs}s"
                    );
                    return Ok(HandshakeOutcome::Failed);
                }
            }
        }
    };

    info!("Noise_XX session established with {peer} (session={session_id}, perms={permissions:?})");
    Ok(HandshakeOutcome::Established(EstablishedSession {
        session_id,
        from_device_id,
        peer,
        cipher: Arc::new(cipher),
        client_caps,
        negotiated,
        permissions,
    }))
}

fn detect_host_codecs() -> Vec<VideoCodec> {
    let mut codecs = Vec::new();
    if VideoEncoder::is_supported(AetherCodec::Av1) {
        codecs.push(VideoCodec::Av1);
    }
    if VideoEncoder::is_supported(AetherCodec::Hevc) {
        codecs.push(VideoCodec::Hevc);
    }
    if VideoEncoder::is_supported(AetherCodec::H264) || codecs.is_empty() {
        codecs.push(VideoCodec::H264);
    }
    codecs
}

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
        // Prefer in-place rebind on the existing ID3D11Device so warm hardware encoders
        // stay alive across Default <-> Winlogon switches without tearing down the GPU context.
        if let Some(ref mut cap) = self.inner {
            if cap.rebind().is_ok() {
                return Ok(());
            }
        }
        // Drop the old IDXGIOutputDuplication & ID3D11Device BEFORE creating the new one.
        // Windows refuses/freezes DuplicateOutput on Winlogon if the old handle is still open.
        self.inner = None;
        let fresh = DxgiCapture::new(self.output_idx)
            .ok_or_else(|| format!("DxgiCapture::new({}) returned None", self.output_idx))?;
        self.inner = Some(fresh);
        Ok(())
    }
}

impl DxgiCaptureSource {
    fn try_rebind(&mut self) -> bool {
        self.inner.as_mut().is_some_and(|cap| cap.rebind().is_ok())
    }

    fn repeat_last_frame(
        &mut self,
    ) -> Option<(*mut std::ffi::c_void, *mut std::ffi::c_void, u32, u32)> {
        self.inner.as_mut().and_then(|cap| cap.repeat_last_frame())
    }

    pub(crate) fn desktop_rect(&self) -> Option<(i32, i32, i32, i32)> {
        self.inner.as_ref().and_then(|cap| cap.desktop_rect())
    }

    fn take_cursor_shape(&self, last_gen: &mut u64) -> Option<(u32, u32, u32, u32, Vec<u8>)> {
        self.inner
            .as_ref()
            .and_then(|cap| cap.take_cursor_shape(last_gen))
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn run_session(
    sock: Arc<UdpSocket>,
    injector: Arc<InputInjector>,
    sess: EstablishedSession,
    prewarm: &PrewarmCoordinator,
    stun_bcast_tx: &broadcast::Sender<Vec<u8>>,
    disconnect_session_id: &AtomicU32,
    active_session_id: &AtomicU32,
    shutdown_flag: &AtomicBool,
    host_config: &RwLock<HostConfig>,
    sink: &HostEventSink,
    buf: &mut [u8],
) -> Option<(Vec<u8>, SocketAddr)> {
    // Mark the session active immediately so any background UDP hole-punch spray stops right away.
    active_session_id.store(sess.session_id, Ordering::SeqCst);

    let start = Instant::now();
    let last_client_rx_ms = Arc::new(AtomicU64::new(0));
    let latest_video_proc_us = Arc::new(AtomicU32::new(0));

    // Spawn the dedicated UDP receive task BEFORE VDD attach / monitor blanking / DXGI init
    // so client keepalive Ping -> Pong replies immediately (<1ms) during Windows display changes.
    let rx_stop = Arc::new(AtomicBool::new(false));
    let (rx_tx, mut rx_rx) = mpsc::channel::<(Vec<u8>, SocketAddr)>(64);
    let rx_task = {
        let rx_sock = Arc::clone(&sock);
        let rx_stop_flag = Arc::clone(&rx_stop);
        let rx_stun_tx = stun_bcast_tx.clone();
        let rx_video_proc_us = Arc::clone(&latest_video_proc_us);
        let rx_last_ms = Arc::clone(&last_client_rx_ms);
        let rx_session_id = sess.session_id;
        tokio::spawn(async move {
            let mut rbuf = vec![0u8; 65536];
            while !rx_stop_flag.load(Ordering::Relaxed) {
                let recv_res =
                    tokio::time::timeout(Duration::from_millis(50), rx_sock.recv_from(&mut rbuf))
                        .await;
                let Ok(Ok((ilen, src_addr))) = recv_res else {
                    continue;
                };
                if is_stun_binding_response(&rbuf[..ilen]) {
                    let _ = rx_stun_tx.send(rbuf[..ilen].to_vec());
                    continue;
                }
                if let Ok((ihdr, _)) = PacketHeader::decode(&rbuf[..ilen]) {
                    if ihdr.session_id == rx_session_id {
                        rx_last_ms.store(start.elapsed().as_millis() as u64, Ordering::Relaxed);
                        if ihdr.packet_type == PacketType::Ping {
                            let proc_us = rx_video_proc_us.load(Ordering::Relaxed);
                            let pong = encode_packet(
                                &PacketHeader::new(PacketType::Pong, rx_session_id, ihdr.sequence),
                                &proc_us.to_le_bytes(),
                            );
                            let _ = rx_sock.send_to(&pong, src_addr).await;
                            continue;
                        }
                    }
                }
                let _ = rx_tx.try_send((rbuf[..ilen].to_vec(), src_addr));
            }
        })
    };

    let cfg_snapshot = host_config.read().map(|c| c.clone()).unwrap_or_default();
    let gate = PermissionGate::new(sess.permissions);
    let input_sink = WinInputSink::new(Arc::clone(&injector));
    let target_spec = PrewarmSpec::from_caps(&sess.client_caps, &cfg_snapshot);
    // Remember this client's display spec so subsequent IncomingConnect events pre-warm
    // the exact VDD + DXGI pipeline while UDP punching is still running.
    prewarm.remember_client_spec(&sess.from_device_id, target_spec);

    let (vdd, mut output_idx, mut vdd_attached, mut monitors_blanked, _tablet_mode_guard, mut capture) =
        if let Some(warm) = prewarm.take_for_session(sess.session_id, target_spec).await {
            (
                warm.vdd,
                warm.output_idx,
                warm.vdd_attached,
                warm.monitors_blanked,
                warm.tablet_mode_guard,
                warm.capture,
            )
        } else {
            let vdd = WinVirtualDisplay::new();
            let (output_idx, vdd_attached) = if sess.client_caps.use_vdd {
                let vdd_spec = target_spec.display_spec();
                match vdd.attach_spec(&vdd_spec, &injector) {
                    Some(idx) => (idx, true),
                    None => (
                        sess.client_caps
                            .target_display_index
                            .unwrap_or(cfg_snapshot.stream_settings.output_index),
                        false,
                    ),
                }
            } else {
                let chosen_idx = sess
                    .client_caps
                    .target_display_index
                    .unwrap_or(cfg_snapshot.stream_settings.output_index);
                injector.reset_display_rect();
                info!(
                    "Client disabled VDD (use_vdd=false); using display {chosen_idx}"
                );
                (chosen_idx, false)
            };

            let mut monitors_blanked = false;
            let want_privacy_blank = sess
                .client_caps
                .privacy_blank_monitors
                .unwrap_or(cfg_snapshot.stream_settings.privacy_blank_monitors);
            if vdd_attached && want_privacy_blank {
                match vdd.set_physical_monitors_enabled(false) {
                    Ok(()) => {
                        monitors_blanked = true;
                        info!(
                            "Privacy mode enabled: physical monitors blanked while VDD is active"
                        );
                    }
                    Err(e) => {
                        warn!("Privacy mode failed to blank physical monitors: {e}");
                    }
                }
            }

            let tablet_mode_guard = if cfg_snapshot.stream_settings.auto_tablet_mode {
                let guard = TabletModeGuard::acquire();
                if guard.is_active() {
                    info!("Auto Tablet Mode enabled (registry backup saved; will restore on disconnect)");
                }
                Some(guard)
            } else {
                None
            };

            let Some(capture) = DxgiCaptureSource::new(output_idx) else {
                active_session_id.store(0, Ordering::SeqCst);
                rx_stop.store(true, Ordering::Relaxed);
                let _ = rx_task.await;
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
            (
                vdd,
                output_idx,
                vdd_attached,
                monitors_blanked,
                tablet_mode_guard,
                capture,
            )
        };
    info!("DXGI capture initialized on output_idx={output_idx} (vdd_attached={vdd_attached})");
    sink(HostEvent::SessionStarted {
        session_id: sess.session_id,
        peer: sess.peer.to_string(),
        route: Route::P2p,
        codec: sess.negotiated.codec,
    });

    let pkt_seq = Arc::new(AtomicU32::new(1));
    // Push initial active display list to client so multi-monitor selector is populated immediately.
    send_display_list(
        &sock,
        &sess,
        &pkt_seq,
        output_idx,
        vdd_attached,
        monitors_blanked,
        target_spec,
    )
    .await;
    let audio_stop = Arc::new(AtomicBool::new(false));
    let audio_task = if cfg_snapshot.stream_settings.audio_enabled {
        Some(spawn_audio_task(
            Arc::clone(&sock),
            Arc::clone(&sess.cipher),
            Arc::clone(&pkt_seq),
            Arc::clone(&audio_stop),
            sess.session_id,
            sess.peer,
        ))
    } else {
        info!("Host audio loopback disabled by StreamSettings");
        None
    };

    let stat_bytes_atomic = Arc::new(AtomicU64::new(0));
    let stat_net_us_atomic = Arc::new(AtomicU64::new(0));
    let latest_loss_ppm = Arc::new(AtomicU32::new(0));
    let latest_rtt_us = Arc::new(AtomicU32::new(0));
    let (video_tx, video_rx) = mpsc::channel::<(u32, bool, Vec<u8>)>(8);
    let video_tx_task = spawn_video_tx_task(
        Arc::clone(&sock),
        Arc::clone(&sess.cipher),
        Arc::clone(&pkt_seq),
        Arc::clone(&stat_bytes_atomic),
        Arc::clone(&stat_net_us_atomic),
        Arc::clone(&latest_loss_ppm),
        sess.session_id,
        sess.peer,
        video_rx,
    );

    let aether_codec = match sess.negotiated.codec {
        VideoCodec::Av1 => AetherCodec::Av1,
        VideoCodec::Hevc => AetherCodec::Hevc,
        VideoCodec::H264 => AetherCodec::H264,
    };
    let target_fps = sess.client_caps.max_fps.clamp(30, 240);
    let frame_period = Duration::from_micros(1_000_000 / target_fps as u64);

    let effective_max_kbps = cfg_snapshot
        .stream_settings
        .max_bitrate_kbps
        .map(|cap| {
            cap.clamp(2_000, 150_000)
                .min(sess.negotiated.max_bitrate_kbps)
        })
        .unwrap_or(sess.negotiated.max_bitrate_kbps);
    let effective_min_kbps = cfg_snapshot
        .stream_settings
        .min_bitrate_kbps
        .unwrap_or(1_000)
        .clamp(500, effective_max_kbps);
    let initial_kbps = sess
        .negotiated
        .initial_bitrate_kbps
        .clamp(effective_min_kbps, effective_max_kbps);

    let mut encoder: Option<VideoEncoder> = None;
    let mut encoder_device_key: Option<(usize, u32, u32)> = None;
    let mut encoded_buf = vec![0u8; 2 * 1024 * 1024];
    let mut frame_seq = 1u32;
    let mut next_frame_deadline = Instant::now();
    let mut last_encoded_instant = next_frame_deadline;
    let mut last_cursor_gen = 0u64;
    // Give the session a fresh keepalive baseline after VDD / DXGI initialization completes.
    last_client_rx_ms.store(start.elapsed().as_millis() as u64, Ordering::Relaxed);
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
        if shutdown_flag.load(Ordering::Relaxed)
            || disconnect_session_id.load(Ordering::SeqCst) == sess.session_id
        {
            disconnect_session_id.store(0, Ordering::SeqCst);
            info!("Host requested disconnect for session={}", sess.session_id);
            end_reason = EndReason::HostDisconnected;
            break 'session;
        }
        while let Ok((pkt, src_addr)) = rx_rx.try_recv() {
            let Ok((ihdr, ipayload)) = PacketHeader::decode(&pkt) else {
                continue;
            };
            if ihdr.packet_type == PacketType::HandshakeInit {
                let reject_busy = host_config
                    .read()
                    .map(|c| c.reject_when_busy)
                    .unwrap_or(true);
                if reject_busy && src_addr.ip() != sess.peer.ip() {
                    warn!(
                        "Ignoring HandshakeInit from {src_addr} while busy with active session={}",
                        sess.session_id
                    );
                    continue;
                }
                info!("New HandshakeInit from {src_addr}; restarting session");
                reconnect_pkt = Some((pkt, src_addr));
                end_reason = EndReason::Preempted;
                break 'session;
            }
            if ihdr.session_id != sess.session_id {
                continue;
            }
            if ihdr.packet_type == PacketType::Disconnect {
                info!("Client disconnected cleanly; detaching VDD");
                end_reason = EndReason::ClientDisconnected;
                break 'session;
            }
            handle_client_packet(
                &sock,
                &sess,
                &gate,
                &injector,
                &input_sink,
                &vdd,
                &mut capture,
                &mut output_idx,
                &mut vdd_attached,
                &mut monitors_blanked,
                target_spec,
                &mut encoder_device_key,
                &pkt_seq,
                ihdr,
                ipayload,
                &mut mic_decoder,
                &mut mic_sink,
                &mut mic_missing_warned,
                &mic_render_device,
                &mut mic_pcm,
                &mut ctrl_chan,
                &latest_loss_ppm,
                &latest_rtt_us,
                &latest_video_proc_us,
                &mut force_idr_pending,
                &last_forced_idr,
                &mut abr,
                &mut encoder,
            )
            .await;
        }

        let now_ms = start.elapsed().as_millis() as u64;
        if now_ms.saturating_sub(last_client_rx_ms.load(Ordering::Relaxed)) >= 6_000 {
            info!("Client keepalive timeout (6s); ending session and detaching VDD");
            end_reason = EndReason::Timeout;
            break 'session;
        }

        let acq_timeout_ms = (frame_period.as_millis() as u32 + 2).clamp(6, 18);
        let acq_t0 = Instant::now();
        let acquired = match capture.acquire_frame(acq_timeout_ms) {
            Ok(Some(frame)) => Some(frame),
            Ok(None) => {
                stats.capture_none += 1;
                if !stats.first_capture_logged
                    && stats.capture_none >= 10
                    && stats.capture_none % 30 == 10
                {
                    let _ = input_sink.inject_input(InputEvent::MouseMoveRelative { dx: 0, dy: 0 });
                }
                if force_idr_pending || last_encoded_instant.elapsed() >= Duration::from_millis(200)
                {
                    capture.repeat_last_frame()
                } else {
                    None
                }
            }
            Err(_) => {
                force_idr_pending = true;
                // Try in-place duplication rebind first so the existing ID3D11Device & encoder stay warm.
                let rebound_in_place = capture.try_rebind();
                if !rebound_in_place {
                    // Drop NVENC/MFT encoder FIRST while the old D3D11Device is still alive
                    // to avoid deadlocking the GPU driver during a full device recreate.
                    encoder = None;
                    encoder_device_key = None;
                }
                match if rebound_in_place {
                    match capture.acquire_frame(acq_timeout_ms) {
                        Ok(Some(frame)) => AcquireOutcome::RecoveredFrame(frame),
                        Ok(None) => AcquireOutcome::RecoveredIdle,
                        Err(_) => {
                            encoder = None;
                            encoder_device_key = None;
                            acquire_with_recovery(
                                &mut capture,
                                acq_timeout_ms,
                                RecoveryPolicy::default(),
                            )
                            .await
                        }
                    }
                } else {
                    acquire_with_recovery(&mut capture, acq_timeout_ms, RecoveryPolicy::default())
                        .await
                } {
                    AcquireOutcome::Frame(frame) | AcquireOutcome::RecoveredFrame(frame) => {
                        Some(frame)
                    }
                    AcquireOutcome::Timeout | AcquireOutcome::RecoveredIdle => {
                        stats.capture_none += 1;
                        capture.repeat_last_frame()
                    }
                    AcquireOutcome::Fatal(e) => {
                        warn!("DXGI capture unrecoverable after retries ({e}), ending stream");
                        end_reason = EndReason::CaptureError;
                        break 'session;
                    }
                }
            }
        };

        if let Some((dev, tex, w, h)) = acquired {
            if let Some((cw, ch, hx, hy, rgba)) = capture.take_cursor_shape(&mut last_cursor_gen) {
                const CHUNK_SIZE: usize = 1024;
                let shape_id = (last_cursor_gen & 0xFFFF_FFFF) as u32;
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
                    if let Ok(ct) = sess.cipher.encrypt_with_nonce(seq as u64, &pkt) {
                        let wire = encode_packet(
                            &PacketHeader::new(PacketType::CursorShape, sess.session_id, seq),
                            &ct,
                        );
                        let _ = sock.send_to(&wire, sess.peer).await;
                    }
                }
            }
            let acq_elapsed_us = acq_t0.elapsed().as_micros();
            stats.acq_us += acq_elapsed_us;
            if !stats.first_capture_logged {
                stats.first_capture_logged = true;
                info!("First DXGI frame captured: {w}x{h}");
            }
            let dev_key = (dev as usize, w, h);
            if encoder_device_key != Some(dev_key) {
                encoder = None;
                encoder_device_key = Some(dev_key);
            }
            if encoder.is_none() {
                let scale_pct = sess
                    .client_caps
                    .encode_scale_pct
                    .unwrap_or(100)
                    .clamp(50, 100);
                let enc_w = if scale_pct < 100 {
                    ((w * scale_pct) / 100).clamp(320, w) & !1
                } else {
                    w
                };
                let enc_h = if scale_pct < 100 {
                    ((h * scale_pct) / 100).clamp(240, h) & !1
                } else {
                    h
                };
                let enc = unsafe {
                    VideoEncoder::new_scaled(
                        dev,
                        w,
                        h,
                        enc_w,
                        enc_h,
                        target_fps,
                        initial_kbps,
                        aether_codec,
                        false,
                    )
                };
                if enc.is_none() {
                    warn!("Failed to initialize hardware encoder for {w}x{h} -> {enc_w}x{enc_h}");
                    capture.release_frame();
                    end_reason = EndReason::CaptureError;
                    break 'session;
                }
                encoder = enc;
                info!(
                    "Hardware encoder initialized: capture={w}x{h} -> encode={enc_w}x{enc_h} ({scale_pct}%)@{target_fps}fps ({:?}, {initial_kbps} kbps)",
                    sess.negotiated.codec
                );
            }

            let now = Instant::now();
            // Phase-locked frame pacer (Sunshine-style steady grid): allow ±12.5% VSync/DWM
            // phase tolerance (~1ms at 120fps) without allowing 144/240Hz bursts or drift.
            let phase_tolerance = frame_period / 8;
            if now + phase_tolerance < next_frame_deadline && !force_idr_pending && frame_seq > 2 {
                capture.release_frame();
                continue;
            }
            if now > next_frame_deadline + frame_period {
                next_frame_deadline = now + frame_period;
            } else {
                next_frame_deadline += frame_period;
            }

            let pts = start.elapsed().as_nanos() as i64 / 100;
            let force_idr = frame_seq <= 2 || force_idr_pending;

            let enc_t0 = Instant::now();
            let nbytes = if let Some(ref mut enc) = encoder {
                unsafe { enc.encode_d3d11(tex, pts, force_idr, &mut encoded_buf) }
            } else {
                -1
            };
            let enc_elapsed = enc_t0.elapsed().as_micros();
            capture.release_frame();

            if nbytes > 0 {
                let sample_proc_us = (acq_elapsed_us + enc_elapsed).min(1_000_000) as u32;
                let prev_proc_us = latest_video_proc_us.load(Ordering::Relaxed);
                let next_proc_us = if prev_proc_us == 0 {
                    sample_proc_us
                } else {
                    ((prev_proc_us as u64 * 3 + sample_proc_us as u64) / 4) as u32
                };
                latest_video_proc_us.store(next_proc_us, Ordering::Relaxed);
                if force_idr {
                    force_idr_pending = false;
                    last_forced_idr = Instant::now();
                }
                last_encoded_instant = Instant::now();
                stats.enc_us += enc_elapsed;
                let frame_slice = &encoded_buf[..nbytes as usize];
                let num_chunks = frame_slice.len().div_ceil(MAX_CHUNK_PAYLOAD).clamp(1, 255);
                if !stats.first_encoded_logged {
                    stats.first_encoded_logged = true;
                    let preview: String = frame_slice
                        .iter()
                        .take(12)
                        .map(|b| format!("{b:02x}"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    info!("First encoded frame: seq={frame_seq}, bytes={nbytes}, idr={force_idr}, chunks={num_chunks}, head=[{preview}]");
                } else if force_idr {
                    info!("TX IDR keyframe: seq={frame_seq}, bytes={nbytes}, chunks={num_chunks}");
                }
                if video_tx
                    .try_send((frame_seq, force_idr, frame_slice.to_vec()))
                    .is_ok()
                {
                    stats.frames += 1;
                    frame_seq = frame_seq.wrapping_add(1);
                } else {
                    // Never silently drop an encoded P-frame without incrementing frame_seq & requesting IDR,
                    // otherwise the decoder's DPB reference chain breaks and MediaCodec stalls.
                    frame_seq = frame_seq.wrapping_add(1);
                    force_idr_pending = true;
                }
            } else {
                stats.enc_zero += 1;
            }
        }

        if stats.timer.elapsed() >= Duration::from_secs(2) {
            vdd.ping();
            stats.report_and_reset(
                sess.session_id,
                sess.peer,
                &stat_bytes_atomic,
                &stat_net_us_atomic,
                &latest_rtt_us,
                &latest_loss_ppm,
                sink,
            );
        }
    }

    active_session_id.store(0, Ordering::SeqCst);
    rx_stop.store(true, Ordering::Relaxed);
    let _ = rx_task.await;
    drop(video_tx);
    let _ = video_tx_task.await;
    audio_stop.store(true, Ordering::Relaxed);
    if let Some(task) = audio_task {
        let _ = task.await;
    }
    drop(encoder);
    if monitors_blanked {
        let _ = vdd.set_physical_monitors_enabled(true);
        info!("Privacy mode: physical monitors restored");
    }
    drop(vdd);
    sink(HostEvent::SessionEnded {
        session_id: sess.session_id,
        reason: end_reason,
    });
    reconnect_pkt
}

async fn send_display_list(
    sock: &UdpSocket,
    sess: &EstablishedSession,
    pkt_seq: &AtomicU32,
    active_index: u32,
    vdd_attached: bool,
    monitors_blanked: bool,
    target_spec: PrewarmSpec,
) {
    let mut displays: Vec<DisplayInfo> = list_displays_json()
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default();
    // Always include Aether Virtual Display in Display Manager so client can toggle it ON/OFF individually
    if !vdd_attached && !displays.iter().any(|d| d.is_virtual) {
        displays.push(DisplayInfo {
            index: 9999,
            id: "vdd".into(),
            name: "Aether Virtual Display".into(),
            width: target_spec.width,
            height: target_spec.height,
            left: 0,
            top: 0,
            is_primary: false,
            is_virtual: true,
            enabled: false,
        });
    }
    let msg = ControlMessage::DisplayList {
        displays,
        active_index,
        vdd_attached,
        monitors_blanked,
    };
    if let Ok(payload) = serde_json::to_vec(&msg) {
        let seq = pkt_seq.fetch_add(1, Ordering::Relaxed);
        if let Ok(ct) = sess.cipher.encrypt_with_nonce(seq as u64, &payload) {
            let wire = encode_packet(
                &PacketHeader::new(PacketType::ControlReliable, sess.session_id, seq),
                &ct,
            );
            let _ = sock.send_to(&wire, sess.peer).await;
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_client_packet(
    sock: &UdpSocket,
    sess: &EstablishedSession,
    gate: &PermissionGate,
    injector: &InputInjector,
    input_sink: &WinInputSink,
    vdd: &WinVirtualDisplay,
    capture: &mut DxgiCaptureSource,
    output_idx: &mut u32,
    vdd_attached: &mut bool,
    monitors_blanked: &mut bool,
    target_spec: PrewarmSpec,
    encoder_device_key: &mut Option<(usize, u32, u32)>,
    pkt_seq: &AtomicU32,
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
                        let mut samples = Vec::with_capacity(sample_count);
                        for chunk in raw.chunks_exact(2) {
                            samples.push(i16::from_le_bytes([chunk[0], chunk[1]]));
                        }
                        if mic_sink.is_none() {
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
                        if let Some(ref mut sink) = mic_sink {
                            sink.write_i16(&samples);
                        }
                    }
                } else if let Some(ref mut dec) = mic_decoder {
                    if let Ok(frames) = dec.decode(&pt, mic_pcm, false) {
                        if mic_sink.is_none() {
                            match AudioPlayer::new_for_virtual_mic(48_000, 2, mic_render_device) {
                                Some((player, dev_name)) => {
                                    info!("Android mic routed to virtual render device: '{dev_name}' (48000Hz/2ch)");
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
                        if let Some(ref mut sink) = mic_sink {
                            sink.write_i16(&mic_pcm[..frames * 2]);
                        }
                    }
                }
            }
        }
        PacketType::ControlReliable => {
            if let Ok(pt) = sess.cipher.decrypt_with_nonce(hdr.sequence as u64, payload) {
                let ack = encode_packet(
                    &PacketHeader::new(PacketType::ControlAck, sess.session_id, hdr.sequence),
                    &[],
                );
                let _ = sock.send_to(&ack, sess.peer).await;

                // Handle stateless display/control commands immediately without blocking on reorder buffer.
                let direct_msg = serde_json::from_slice::<ControlMessage>(&pt).ok();
                if let Some(ref cmsg) = direct_msg {
                    if gate.allow_control(cmsg) {
                        match cmsg {
                            ControlMessage::ListDisplays => {
                                send_display_list(
                                    sock,
                                    sess,
                                    pkt_seq,
                                    *output_idx,
                                    *vdd_attached,
                                    *monitors_blanked,
                                    target_spec,
                                )
                                .await;
                            }
                            ControlMessage::SwitchDisplay { output_index } => {
                                let target = *output_index;
                                if target != *output_idx {
                                    info!("Client requested live display switch: {} -> {target}", *output_idx);
                                    if let Some(new_cap) = DxgiCaptureSource::new(target) {
                                        *encoder = None;
                                        *encoder_device_key = None;
                                        *capture = new_cap;
                                        *output_idx = target;
                                        *force_idr_pending = true;
                                        if let Some((l, t, r, b)) = capture.desktop_rect() {
                                            injector.set_display_rect(l, t, r, b);
                                            info!("Mouse absolute rect mapped to display {target}: ({l},{t}) -> ({r},{b})");
                                        }
                                    } else {
                                        warn!("Failed to switch capture to display {target}");
                                    }
                                }
                                send_display_list(
                                    sock,
                                    sess,
                                    pkt_seq,
                                    *output_idx,
                                    *vdd_attached,
                                    *monitors_blanked,
                                    target_spec,
                                )
                                .await;
                            }
                            ControlMessage::SetPrivacyBlank { enabled } => {
                                if *vdd_attached {
                                    match vdd.set_physical_monitors_enabled(!*enabled) {
                                        Ok(()) => {
                                            *monitors_blanked = *enabled;
                                            info!("Client toggled privacy blank monitors -> {enabled}");
                                            // Topology change may shift VDD's DXGI output index and desktop rect
                                            let new_vdd_idx = unsafe {
                                                aether_win_native::aether_vdd_get_dxgi_output_index()
                                            };
                                            if new_vdd_idx >= 0 {
                                                let target = new_vdd_idx as u32;
                                                if target != *output_idx {
                                                    if let Some(new_cap) = DxgiCaptureSource::new(target) {
                                                        *encoder = None;
                                                        *encoder_device_key = None;
                                                        *capture = new_cap;
                                                        *output_idx = target;
                                                        *force_idr_pending = true;
                                                        info!("Rebound capture to VDD output_idx={target} after privacy toggle");
                                                    }
                                                }
                                            }
                                            if let Some((l, t, r, b)) = capture.desktop_rect() {
                                                injector.set_display_rect(l, t, r, b);
                                                info!("Mouse rect updated after privacy toggle: ({l},{t}) -> ({r},{b})");
                                            }
                                        }
                                        Err(e) => {
                                            warn!("Failed to toggle privacy blank monitors ({enabled}): {e}");
                                        }
                                    }
                                }
                                send_display_list(
                                    sock,
                                    sess,
                                    pkt_seq,
                                    *output_idx,
                                    *vdd_attached,
                                    *monitors_blanked,
                                    target_spec,
                                )
                                .await;
                            }
                            ControlMessage::SetDisplayEnabled {
                                id,
                                is_virtual,
                                enabled,
                            } => {
                                if *is_virtual {
                                    if *enabled && !*vdd_attached {
                                        if let Some(new_idx) =
                                            vdd.attach_spec(&target_spec.display_spec(), injector)
                                        {
                                            *vdd_attached = true;
                                            info!("Live-attached VDD at output_idx={new_idx}");
                                        } else {
                                            warn!("Live attach VDD failed");
                                        }
                                    } else if !*enabled && *vdd_attached {
                                        // Always restore physical monitors before detaching VDD
                                        if *monitors_blanked {
                                            let _ = vdd.set_physical_monitors_enabled(true);
                                            *monitors_blanked = false;
                                        }
                                        let cur_vdd_idx = unsafe {
                                            aether_win_native::aether_vdd_get_dxgi_output_index()
                                        };
                                        vdd.detach_active();
                                        *vdd_attached = false;
                                        info!("Live-detached VDD");
                                        if cur_vdd_idx >= 0 && *output_idx == cur_vdd_idx as u32 {
                                            if let Some(new_cap) = DxgiCaptureSource::new(0) {
                                                *encoder = None;
                                                *encoder_device_key = None;
                                                *capture = new_cap;
                                                *output_idx = 0;
                                                *force_idr_pending = true;
                                                if let Some((l, t, r, b)) = capture.desktop_rect() {
                                                    injector.set_display_rect(l, t, r, b);
                                                }
                                            }
                                        }
                                    }
                                } else {
                                    match set_display_enabled(id, *enabled) {
                                        Ok(()) => {
                                            info!("Client toggled physical display '{id}' -> {enabled}");
                                            // Rebind capture if active output index shifted or was disabled
                                            let active_list: Vec<DisplayInfo> = list_displays_json()
                                                .and_then(|j| serde_json::from_str(&j).ok())
                                                .unwrap_or_default();
                                            let physical_on = active_list
                                                .iter()
                                                .filter(|d| !d.is_virtual && d.enabled)
                                                .count();
                                            *monitors_blanked = *vdd_attached && physical_on == 0;
                                            let still_valid = active_list
                                                .iter()
                                                .any(|d| d.enabled && d.index == *output_idx);
                                            if !still_valid {
                                                if let Some(fallback) =
                                                    active_list.iter().find(|d| d.enabled)
                                                {
                                                    if let Some(new_cap) =
                                                        DxgiCaptureSource::new(fallback.index)
                                                    {
                                                        *encoder = None;
                                                        *encoder_device_key = None;
                                                        *capture = new_cap;
                                                        *output_idx = fallback.index;
                                                        *force_idr_pending = true;
                                                    }
                                                }
                                            }
                                            if let Some((l, t, r, b)) = capture.desktop_rect() {
                                                injector.set_display_rect(l, t, r, b);
                                            }
                                        }
                                        Err(rc) => {
                                            warn!("Failed to toggle physical display '{id}' -> {enabled} (rc={rc})");
                                        }
                                    }
                                }
                                send_display_list(
                                    sock,
                                    sess,
                                    pkt_seq,
                                    *output_idx,
                                    *vdd_attached,
                                    *monitors_blanked,
                                    target_spec,
                                )
                                .await;
                            }
                            ControlMessage::ClipboardText { text } => {
                                clipboard_set_text(text);
                                info!("Clipboard sync applied ({} chars)", text.len());
                            }
                            ControlMessage::RequestKeyframe => {
                                *force_idr_pending = true;
                            }
                            _ => {}
                        }
                    }
                } else if ctrl_chan.on_receive(hdr.sequence, &pt).is_ok() {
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
        }
        PacketType::Feedback => {
            if let Ok(pt) = sess.cipher.decrypt_with_nonce(hdr.sequence as u64, payload) {
                if let Ok(fb) = serde_json::from_slice::<FeedbackPacket>(&pt) {
                    latest_loss_ppm.store(fb.loss_rate_ppm, Ordering::Relaxed);
                    latest_rtt_us.store(fb.rtt_us, Ordering::Relaxed);
                    if fb.loss_rate_ppm >= 1_000
                        && last_forced_idr.elapsed() >= Duration::from_millis(1_000)
                    {
                        *force_idr_pending = true;
                        info!(
                            "RFI: forcing IDR keyframe (client loss_ppm={}, last_good={})",
                            fb.loss_rate_ppm, fb.last_good_frame_id
                        );
                    }
                    if let Some(new_kbps) = abr.on_feedback(&fb) {
                        if let Some(ref mut enc) = encoder {
                            enc.set_bitrate(new_kbps);
                        }
                        info!(
                            "ABR adjusted target bitrate -> {new_kbps} kbps (loss_ppm={}, rtt_us={})",
                            fb.loss_rate_ppm, fb.rtt_us
                        );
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
            let pong = encode_packet(
                &PacketHeader::new(PacketType::Pong, sess.session_id, hdr.sequence),
                &proc_us.to_le_bytes(),
            );
            let _ = sock.send_to(&pong, sess.peer).await;
        }
        _ => {}
    }
}

fn spawn_audio_task(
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
                    // Linear resample to 48kHz stereo so Opus always encodes at its native rate
                    let out_frames =
                        ((in_frames as u64 * target_rate as u64) / src_rate as u64).max(1) as usize;
                    for i in 0..out_frames {
                        let pos = (i as f64) * (in_frames as f64) / (out_frames as f64);
                        let idx0 = (pos.floor() as usize).min(in_frames - 1);
                        let idx1 = (idx0 + 1).min(in_frames - 1);
                        let frac = pos - idx0 as f64;
                        let l = pcm[idx0 * 2] as f64 * (1.0 - frac) + pcm[idx1 * 2] as f64 * frac;
                        let r = pcm[idx0 * 2 + 1] as f64 * (1.0 - frac)
                            + pcm[idx1 * 2 + 1] as f64 * frac;
                        pcm_carry.push(l.round().clamp(-32768.0, 32767.0) as i16);
                        pcm_carry.push(r.round().clamp(-32768.0, 32767.0) as i16);
                    }
                }
            }

            const CHUNK_SAMPLES: usize = 240 * 2; // 5ms stereo @ 48kHz
            let mut consumed = 0usize;
            while consumed + CHUNK_SAMPLES <= pcm_carry.len() {
                if let Ok(opus_len) = opus_enc.encode(
                    &pcm_carry[consumed..consumed + CHUNK_SAMPLES],
                    &mut opus_buf,
                ) {
                    let mut payload = Vec::with_capacity(4 + opus_len);
                    payload.extend_from_slice(&target_rate.to_le_bytes());
                    payload.extend_from_slice(&opus_buf[..opus_len]);
                    let seq = pkt_seq.fetch_add(1, Ordering::Relaxed);
                    if let Ok(ct) = cipher.encrypt_with_nonce(seq as u64, &payload) {
                        let pkt = encode_packet(
                            &PacketHeader::new(PacketType::AudioFrame, session_id, seq),
                            &ct,
                        );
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
fn spawn_video_tx_task(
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
                let data_shards = (chunk_slice.len() + 4)
                    .div_ceil(MAX_SHARD_BYTES)
                    .clamp(1, MAX_DATA_SHARDS);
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
                        let pkt = encode_packet(
                            &PacketHeader::new(PacketType::VideoShard, session_id, seq),
                            &ct,
                        );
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

struct SessionStats {
    timer: Instant,
    frames: u64,
    enc_us: u128,
    acq_us: u128,
    capture_none: u64,
    enc_zero: u64,
    first_capture_logged: bool,
    first_encoded_logged: bool,
}

impl SessionStats {
    fn new() -> Self {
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
    fn report_and_reset(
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
            sink(HostEvent::SessionStats {
                session_id,
                fps,
                bitrate_kbps,
                rtt_ms,
                loss_ppm,
            });
        } else {
            stat_bytes.store(0, Ordering::Relaxed);
            stat_net_us.store(0, Ordering::Relaxed);
            info!(
                "Host idle (0 frames sent in 2s): dxgi_none={}, enc_zero={}",
                self.capture_none, self.enc_zero
            );
            sink(HostEvent::SessionStats {
                session_id,
                fps: 0.0,
                bitrate_kbps: 0,
                rtt_ms,
                loss_ppm,
            });
        }
        self.timer = Instant::now();
        self.frames = 0;
        self.enc_us = 0;
        self.acq_us = 0;
        self.capture_none = 0;
        self.enc_zero = 0;
    }
}
