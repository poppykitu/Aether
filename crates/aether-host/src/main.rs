use aether_host::abr::AbrController;
use aether_host::permissions::PermissionGate;
use aether_nat::mdns::{send_lan_beacon, LanBeacon};
use aether_nat::signaling_client::{SignalMsg, SignalingClient};
use aether_nat::stun::{is_stun_binding_response, PeerNetworkProfile};
use aether_nat::{build_adaptive_targets, profile_nat_with_rx, tune_low_latency_udp_socket};
use aether_proto::{
    compute_parity_shards, encode_packet, negotiate_stream_config, recommended_max_bitrate_kbps,
    AetherKeypair, ClientPermissions, ControlMessage, DecoderCapabilities, FecEncoder,
    FeedbackPacket, HandshakeSession, InputEvent, OpusAudioDecoder, OpusAudioEncoder, PacketHeader,
    PacketType, ReliableControlChannel, VideoCodec,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use aether_win_native::{
    aether_encoder_create, aether_encoder_destroy, aether_encoder_encode_d3d11,
    aether_encoder_is_supported, aether_encoder_set_bitrate, aether_input_init,
    aether_input_key_scancode, aether_input_mouse_abs, aether_input_mouse_button,
    aether_input_mouse_rel, aether_input_mouse_wheel, aether_input_reset_display_rect,
    aether_input_set_display_rect, aether_input_touch, aether_vdd_attach, aether_vdd_detach,
    aether_vdd_get_desktop_rect, aether_vdd_get_dxgi_output_index, aether_vdd_ping,
    clipboard_set_text, AetherCodec, AetherDisplaySpec, AudioLoopback, AudioPlayer, DxgiCapture,
};
use std::net::SocketAddr;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tracing::{info, warn};

const MAX_SHARD_BYTES: usize = 1300;
const MAX_DATA_SHARDS: usize = 180;
const MAX_CHUNK_PAYLOAD: usize = MAX_DATA_SHARDS * MAX_SHARD_BYTES - 4;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()))
        .init();

    let bind_addr: SocketAddr = std::env::var("AETHER_HOST_ADDR")
        .unwrap_or_else(|_| "0.0.0.0:48000".into())
        .parse()?;
    let std_sock = std::net::UdpSocket::bind(bind_addr)?;
    std_sock.set_nonblocking(true)?;
    tune_low_latency_udp_socket(&std_sock, 4 * 1024 * 1024, 4 * 1024 * 1024);
    let sock = Arc::new(UdpSocket::from_std(std_sock)?);
    info!("aether-host listening on {bind_addr}");

    // Broadcast LAN discovery beacon every 2 seconds
    let beacon = LanBeacon::new("aether-win-host", "Aether-Windows-Host", bind_addr.port());
    tokio::spawn(async move {
        loop {
            let _ = send_lan_beacon(&beacon).await;
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });

    unsafe { aether_input_init() };

    let host_kp = AetherKeypair::generate()?;
    let host_pub_b64 = B64.encode(&host_kp.public);
    let (stun_bcast_tx, _) = tokio::sync::broadcast::channel::<Vec<u8>>(32);
    if let Ok(signal_url) = std::env::var("AETHER_SIGNAL_URL") {
        let sock_sig = Arc::clone(&sock);
        let stun_bcast_tx_sig = stun_bcast_tx.clone();
        let stun_addr: SocketAddr = std::env::var("AETHER_STUN_ADDR")
            .unwrap_or_else(|_| "35.211.102.215:3478".into())
            .parse()?;
        let token = std::env::var("AETHER_GOOGLE_TOKEN").unwrap_or_else(|_| "dev:owner".into());
        let dev_id = std::env::var("AETHER_DEVICE_ID").unwrap_or_else(|_| "aether-win-host".into());
        tokio::spawn(async move {
            match SignalingClient::connect_and_register(
                &signal_url,
                &token,
                &dev_id,
                "Aether-Windows-Host",
                true,
                &host_pub_b64,
            )
            .await
            {
                Ok((mut client, sub, _)) => {
                    info!("Registered on GCP signaling as sub={sub}, device={dev_id}");
                    while let Ok(msg) = client.recv().await {
                        if let SignalMsg::IncomingConnect {
                            from_device_id,
                            session_id,
                            candidates,
                            profile,
                            ..
                        } = msg
                        {
                            info!(
                                "IncomingConnect from={from_device_id} session={session_id} raw_cands={candidates:?}"
                            );
                            let mut stun_rx = stun_bcast_tx_sig.subscribe();
                            let my_profile =
                                profile_nat_with_rx(&sock_sig, stun_addr, Some(&mut stun_rx))
                                    .await;
                            let remote_profile = profile
                                .unwrap_or_else(|| PeerNetworkProfile::from_candidates(candidates));
                            info!(
                                "True P2P NAT profile: local={:?} (ip={:?}, p1={:?}, p2={:?}, delta={}, cands={:?}), remote={:?} (ip={:?}, p1={:?}, p2={:?}, delta={}, cands={:?})",
                                my_profile.nat_type, my_profile.public_ip, my_profile.port_1, my_profile.port_2, my_profile.delta, my_profile.candidates,
                                remote_profile.nat_type, remote_profile.public_ip, remote_profile.port_1, remote_profile.port_2, remote_profile.delta, remote_profile.candidates
                            );
                            let _ = client
                                .send(&SignalMsg::ConnectAnswer {
                                    target_device_id: from_device_id,
                                    session_id,
                                    accepted: true,
                                    candidates: my_profile.candidates.clone(),
                                    noise_public_key_b64: host_pub_b64.clone(),
                                    profile: Some(my_profile.clone()),
                                })
                                .await;
                            // Phase 3: Adaptive True P2P UDP hole-punching (Zero-Relay)
                            let targets = build_adaptive_targets(&my_profile, &remote_profile);
                            let primary_cands = remote_profile.candidates.clone();
                            info!(
                                "Host starting adaptive UDP spray: session={session_id} primary_cands={} predicted+spray_targets={}",
                                primary_cands.len(),
                                targets.len()
                            );
                            let ping = encode_packet(
                                &PacketHeader::new(PacketType::Ping, session_id, 1),
                                b"ICE",
                            );
                            let sock_punch = Arc::clone(&sock_sig);
                            tokio::spawn(async move {
                                let mut cursor = 0usize;
                                let batch_size = 50usize;
                                for tick in 0..280u32 {
                                    for c in &primary_cands {
                                        let _ = sock_punch.send_to(&ping, c.addr).await;
                                    }
                                    if !targets.is_empty() {
                                        let end = (cursor + batch_size).min(targets.len());
                                        for &addr in &targets[cursor..end] {
                                            let _ = sock_punch.send_to(&ping, addr).await;
                                        }
                                        cursor = if end >= targets.len() { 0 } else { end };
                                    }
                                    if tick % 80 == 79 {
                                        info!(
                                            "Host spray progress: session={session_id} tick={}/280 cursor={}/{}",
                                            tick + 1,
                                            cursor,
                                            targets.len()
                                        );
                                    }
                                    tokio::time::sleep(Duration::from_millis(25)).await;
                                }
                                info!("Host spray finished (7s) for session={session_id}");
                            });
                        }
                    }
                }
                Err(e) => warn!("Signaling connection failed (LAN mode still active): {e}"),
            }
        });
    }

    let mut buf = vec![0u8; 65536];
    let mut pending_handshake: Option<(Vec<u8>, SocketAddr)> = None;

    loop {
        // Wait for HandshakeInit from an Aether Client (or use pending reconnect packet)
        let (len, peer) = if let Some((pkt, p)) = pending_handshake.take() {
            let n = pkt.len().min(buf.len());
            buf[..n].copy_from_slice(&pkt[..n]);
            (n, p)
        } else {
            sock.recv_from(&mut buf).await?
        };
        if is_stun_binding_response(&buf[..len]) {
            let _ = stun_bcast_tx.send(buf[..len].to_vec());
            continue;
        }
        let Ok((hdr, payload)) = PacketHeader::decode(&buf[..len]) else {
            continue;
        };
        if hdr.packet_type == PacketType::Ping {
            info!("RX ICE Ping from {peer} (session={}, seq={}) -> TX Pong", hdr.session_id, hdr.sequence);
            let pong = encode_packet(
                &PacketHeader::new(PacketType::Pong, hdr.session_id, hdr.sequence),
                b"ICE",
            );
            let _ = sock.send_to(&pong, peer).await;
            continue;
        }
        if hdr.packet_type != PacketType::HandshakeInit {
            continue;
        }
        let session_id = hdr.session_id;
        info!("Incoming Aether HandshakeInit from {peer} (session={session_id}, payload={}B)", payload.len());

        let mut hs = HandshakeSession::new_responder(&host_kp)?;
        let caps_bytes = match hs.read_message(payload) {
            Ok(b) => b,
            Err(e) => {
                warn!("HandshakeInit Noise read_message failed from {peer}: {e}");
                continue;
            }
        };
        let client_caps: DecoderCapabilities = match serde_json::from_slice(&caps_bytes) {
            Ok(c) => c,
            Err(e) => {
                warn!("HandshakeInit caps JSON parse failed from {peer}: {e}");
                continue;
            }
        };
        info!("Client DecoderCapabilities: {client_caps:?}");

        let mut host_codecs = Vec::new();
        unsafe {
            if aether_encoder_is_supported(AetherCodec::Av1) {
                host_codecs.push(VideoCodec::Av1);
            }
            if aether_encoder_is_supported(AetherCodec::Hevc) {
                host_codecs.push(VideoCodec::Hevc);
            }
            if aether_encoder_is_supported(AetherCodec::H264) {
                host_codecs.push(VideoCodec::H264);
            }
        }
        if host_codecs.is_empty() {
            host_codecs.push(VideoCodec::H264);
        }
        info!("Host supported HW codecs: {host_codecs:?}");
        let selected_codec = [VideoCodec::Av1, VideoCodec::Hevc, VideoCodec::H264]
            .into_iter()
            .find(|c| client_caps.hw_codecs.contains(c) && host_codecs.contains(c))
            .unwrap_or(VideoCodec::H264);
        let budget_w = client_caps.max_width.clamp(1280, 3840);
        let budget_h = client_caps.max_height.clamp(720, 2160);
        let budget_fps = client_caps.max_fps.clamp(30, 240);
        let max_kbps = recommended_max_bitrate_kbps(selected_codec, budget_w, budget_h, budget_fps);
        let negotiated = negotiate_stream_config(&client_caps, &host_codecs, true, false, max_kbps);
        info!("Negotiated stream config: {negotiated:?}");

        let m2 = hs.write_message(&serde_json::to_vec(&negotiated)?)?;
        let resp = encode_packet(&PacketHeader::new(PacketType::HandshakeResp, session_id, 1), &m2);
        sock.send_to(&resp, peer).await?;
        info!("Sent HandshakeResp ({}B) to {peer}, waiting for HandshakeFin...", resp.len());

        // Wait for HandshakeFin while ignoring punch Ping/Pong and duplicate HandshakeInit
        let hs_deadline = Instant::now() + Duration::from_secs(5);
        let mut dup_init_count = 0u32;
        let fin_payload_opt = loop {
            let rem = hs_deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                warn!("HandshakeFin timeout from {peer} (session={session_id}, dup_inits={dup_init_count})");
                break None;
            }
            let Ok(Ok((len3, peer3))) = tokio::time::timeout(rem, sock.recv_from(&mut buf)).await else {
                warn!("HandshakeFin timeout from {peer} (session={session_id}, dup_inits={dup_init_count})");
                break None;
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
                    if dup_init_count <= 3 || dup_init_count % 10 == 0 {
                        info!("Duplicate HandshakeInit #{dup_init_count} from {peer} while waiting HandshakeFin; resending HandshakeResp");
                        let _ = sock.send_to(&resp, peer).await;
                    }
                    continue;
                } else {
                    info!("New HandshakeInit from {peer3} (session={}) preempting pending handshake", hdr3.session_id);
                    pending_handshake = Some((buf[..len3].to_vec(), peer3));
                    break None;
                }
            }
            if peer3 == peer && hdr3.session_id == session_id && hdr3.packet_type == PacketType::HandshakeFin {
                break Some(payload3.to_vec());
            }
        };
        let Some(fin_payload) = fin_payload_opt else {
            continue;
        };
        if let Err(e) = hs.read_message(&fin_payload) {
            warn!("HandshakeFin Noise read_message failed from {peer}: {e}");
            continue;
        }
        let (cipher, _) = hs.into_transport()?;
        let cipher = Arc::new(cipher);
        info!("Noise_XX session established with {peer} (session={session_id})");

        let gate = PermissionGate::new(ClientPermissions::OWNER_FULL);
        let pkt_seq = Arc::new(AtomicU32::new(1));
        let audio_stop = Arc::new(AtomicBool::new(false));
        let vigem = vigem_client::Client::connect().ok().map(Arc::new);
        let mut gamepads: [Option<vigem_client::Xbox360Wired<Arc<vigem_client::Client>>>; 4] =
            [None, None, None, None];

        // Attach SudoMaker Virtual Display matching Client's resolution & FPS (if requested & installed)
        let vdd_spec = AetherDisplaySpec {
            width: client_caps.max_width.clamp(640, 3840),
            height: client_caps.max_height.clamp(480, 2160),
            refresh_num: client_caps.max_fps.clamp(30, 240),
            refresh_den: 1,
            hdr: client_caps.supports_hdr,
        };
        let vdd_id = if client_caps.use_vdd {
            unsafe { aether_vdd_attach(&vdd_spec) }
        } else {
            info!("Client disabled VDD (use_vdd=false); using primary display 0");
            0
        };
        let output_idx = if vdd_id > 0 {
            let idx = unsafe { aether_vdd_get_dxgi_output_index() }.max(0) as u32;
            let (mut l, mut t, mut r, mut b) = (0i32, 0i32, 0i32, 0i32);
            if unsafe { aether_vdd_get_desktop_rect(&mut l, &mut t, &mut r, &mut b) } {
                unsafe { aether_input_set_display_rect(l, t, r, b) };
                info!("Mouse absolute rect mapped to VDD: ({l},{t}) -> ({r},{b})");
            }
            info!(
                "SudoMaker VDD attached ({}x{}@{}Hz) -> DXGI output_index={idx}",
                vdd_spec.width, vdd_spec.height, vdd_spec.refresh_num
            );
            idx
        } else {
            unsafe { aether_input_reset_display_rect() };
            info!("SudoMaker VDD unavailable (rc={vdd_id}); using primary display 0");
            0
        };

        // Spawn WASAPI loopback -> Opus (48kHz stereo, 240 frames = 5ms, ~160 kbps)
        let audio_task = {
            let sock = Arc::clone(&sock);
            let cipher = Arc::clone(&cipher);
            let pkt_seq = Arc::clone(&pkt_seq);
            let stop = Arc::clone(&audio_stop);
            tokio::spawn(async move {
                let Some(mut loopback) = AudioLoopback::new() else {
                    warn!("WASAPI loopback unavailable");
                    return;
                };
                let Ok(opus_enc) = OpusAudioEncoder::new(96_000) else {
                    warn!("Opus encoder init failed");
                    return;
                };
                let sample_rate = loopback.sample_rate();
                let mut pcm = vec![0i16; 2048 * 2];
                let mut opus_buf = [0u8; 512];
                while !stop.load(Ordering::Relaxed) {
                    let frames = loopback.read_i16(&mut pcm);
                    if frames > 0 {
                        let total_samples = (frames as usize) * 2;
                        for chunk in pcm[..total_samples].chunks_exact(240 * 2) {
                            if let Ok(opus_len) = opus_enc.encode(chunk, &mut opus_buf) {
                                let mut payload = Vec::with_capacity(4 + opus_len);
                                payload.extend_from_slice(&sample_rate.to_le_bytes());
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
                        }
                    } else {
                        tokio::time::sleep(Duration::from_millis(2)).await;
                    }
                }
            })
        };
        let mut mic_decoder = OpusAudioDecoder::new().ok();
        let mut mic_sink: Option<AudioPlayer> = None;
        let mut mic_pcm = vec![0i16; 480 * 2];

        let Some(mut capture) = DxgiCapture::new(output_idx) else {
            warn!("DXGI Desktop Duplication unavailable in this session (output_idx={output_idx})");
            if vdd_id > 0 {
                unsafe { aether_vdd_detach(vdd_id as u32) };
            }
            continue;
        };
        info!("DXGI capture initialized on output_idx={output_idx}");

        let mut encoder: *mut aether_win_native::AetherEncoderCtx = std::ptr::null_mut();
        let mut encoded_buf = vec![0u8; 2 * 1024 * 1024];
        let mut frame_seq = 1u32;
        let start = Instant::now();
        let mut stat_timer = Instant::now();
        let mut stat_frames = 0u64;
        let mut stat_enc_us = 0u128;
        let mut stat_acq_us = 0u128;
        let mut stat_capture_none = 0u64;
        let mut stat_enc_zero = 0u64;
        let mut first_capture_logged = false;
        let mut first_encoded_logged = false;
        let aether_codec = match negotiated.codec {
            VideoCodec::Av1 => AetherCodec::Av1,
            VideoCodec::Hevc => AetherCodec::Hevc,
            VideoCodec::H264 => AetherCodec::H264,
        };

        let mut reconnect_pkt: Option<(Vec<u8>, SocketAddr)> = None;
        let mut last_client_rx = Instant::now();
        let mut abr = AbrController::new(negotiated.initial_bitrate_kbps, 1_000, negotiated.max_bitrate_kbps);
        let mut ctrl_chan = ReliableControlChannel::new(Duration::from_millis(150));
        let mut force_idr_pending = false;
        let mut last_forced_idr = Instant::now();
        let target_fps = client_caps.max_fps.clamp(30, 240);
        let frame_period = Duration::from_micros(1_000_000 / target_fps as u64);
        let mut next_frame_due = Instant::now();
        info!("Host stream pacing: target_fps={target_fps}");

        let stat_bytes_atomic = Arc::new(AtomicU64::new(0));
        let stat_net_us_atomic = Arc::new(AtomicU64::new(0));
        let latest_loss_ppm = Arc::new(AtomicU32::new(0));
        let (video_tx, mut video_rx) = tokio::sync::mpsc::channel::<(u32, bool, Vec<u8>)>(4);
        let video_tx_task = {
            let sock = Arc::clone(&sock);
            let cipher = Arc::clone(&cipher);
            let pkt_seq = Arc::clone(&pkt_seq);
            let stat_bytes_a = Arc::clone(&stat_bytes_atomic);
            let stat_net_a = Arc::clone(&stat_net_us_atomic);
            let loss_ppm_a = Arc::clone(&latest_loss_ppm);
            tokio::spawn(async move {
                while let Some((fseq, is_idr, frame_bytes)) = video_rx.recv().await {
                    let net_t0 = Instant::now();
                    let loss_ppm = loss_ppm_a.load(Ordering::Relaxed);
                    let num_chunks = frame_bytes.len().div_ceil(MAX_CHUNK_PAYLOAD).clamp(1, 255);
                    let mut total_sent_shards = 0usize;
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
                                stat_bytes_a.fetch_add(pkt.len() as u64, Ordering::Relaxed);
                                let _ = sock.send_to(&pkt, peer).await;
                            }
                            total_sent_shards += 1;
                            if total_sent_shards % 16 == 0 {
                                let t = Instant::now();
                                while t.elapsed() < Duration::from_micros(50) {
                                    std::hint::spin_loop();
                                }
                            }
                        }
                    }
                    stat_net_a.fetch_add(net_t0.elapsed().as_micros() as u64, Ordering::Relaxed);
                }
            })
        };

        'session: loop {
            // Non-blocking drain of incoming InputState / Ping / Disconnect / HandshakeInit packets
            while let Ok((ilen, src_addr)) = sock.try_recv_from(&mut buf) {
                if let Ok((ihdr, ipayload)) = PacketHeader::decode(&buf[..ilen]) {
                    if ihdr.packet_type == PacketType::HandshakeInit {
                        info!("New HandshakeInit from {src_addr}; restarting session");
                        reconnect_pkt = Some((buf[..ilen].to_vec(), src_addr));
                        break 'session;
                    }
                    if ihdr.session_id == session_id {
                        last_client_rx = Instant::now();
                        if ihdr.packet_type == PacketType::Disconnect {
                            info!("Client disconnected cleanly; detaching VDD");
                            break 'session;
                        }
                        if ihdr.packet_type == PacketType::MicFrame && gate.allow_mic() {
                            if let Ok(pt) = cipher.decrypt_with_nonce(ihdr.sequence as u64, ipayload) {
                                if let Some(ref mut dec) = mic_decoder {
                                    if let Ok(frames) = dec.decode(&pt, &mut mic_pcm, false) {
                                        if mic_sink.is_none() {
                                            mic_sink = AudioPlayer::new(48_000, 2);
                                        }
                                        if let Some(ref mut sink) = mic_sink {
                                            sink.write_i16(&mic_pcm[..frames * 2]);
                                        }
                                    }
                                }
                            }
                        }
                        if ihdr.packet_type == PacketType::ControlReliable {
                            if let Ok(pt) = cipher.decrypt_with_nonce(ihdr.sequence as u64, ipayload) {
                                if let Ok(ack_seq) = ctrl_chan.on_receive(ihdr.sequence, &pt) {
                                    let ack = encode_packet(
                                        &PacketHeader::new(PacketType::ControlAck, session_id, ack_seq),
                                        &[],
                                    );
                                    let _ = sock.send_to(&ack, peer).await;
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
                        if ihdr.packet_type == PacketType::Feedback {
                            if let Ok(pt) = cipher.decrypt_with_nonce(ihdr.sequence as u64, ipayload) {
                                if let Ok(fb) = serde_json::from_slice::<FeedbackPacket>(&pt) {
                                    latest_loss_ppm.store(fb.loss_rate_ppm, Ordering::Relaxed);
                                    if fb.loss_rate_ppm >= 5_000 && last_forced_idr.elapsed() >= Duration::from_millis(1_000) {
                                        force_idr_pending = true;
                                        info!("RFI: forcing IDR keyframe (client loss_ppm={}, last_good={})", fb.loss_rate_ppm, fb.last_good_frame_id);
                                    }
                                    if let Some(new_kbps) = abr.on_feedback(&fb) {
                                        if !encoder.is_null() {
                                            unsafe { aether_encoder_set_bitrate(encoder, new_kbps) };
                                        }
                                        info!("ABR adjusted target bitrate -> {new_kbps} kbps (loss_ppm={}, rtt_us={})", fb.loss_rate_ppm, fb.rtt_us);
                                    }
                                }
                            }
                        }
                        if ihdr.packet_type == PacketType::InputState {
                        if let Ok(pt) = cipher.decrypt_with_nonce(ihdr.sequence as u64, ipayload) {
                            if let Ok(ev) = serde_json::from_slice::<InputEvent>(&pt) {
                                if gate.allow_input(&ev) {
                                    match &ev {
                                        InputEvent::Gamepad(gp) => {
                                            let idx = (gp.player_index as usize).min(3);
                                            if gamepads[idx].is_none() {
                                                if let Some(ref vc) = vigem {
                                                    let mut target = vigem_client::Xbox360Wired::new(
                                                        Arc::clone(vc),
                                                        vigem_client::TargetId::XBOX360_WIRED,
                                                    );
                                                    if target.plugin().is_ok() && target.wait_ready().is_ok() {
                                                        info!("ViGEmBus Xbox 360 controller plugged in (player={idx})");
                                                        gamepads[idx] = Some(target);
                                                    }
                                                }
                                            }
                                            if let Some(ref mut target) = gamepads[idx] {
                                                let xg = vigem_client::XGamepad {
                                                    buttons: vigem_client::XButtons { raw: gp.buttons as u16 },
                                                    left_trigger: gp.left_trigger as u8,
                                                    right_trigger: gp.right_trigger as u8,
                                                    thumb_lx: gp.thumb_lx,
                                                    thumb_ly: gp.thumb_ly,
                                                    thumb_rx: gp.thumb_rx,
                                                    thumb_ry: gp.thumb_ry,
                                                };
                                                let _ = target.update(&xg);
                                            }
                                        }
                                        _ => unsafe { inject_event(&ev) },
                                    }
                                }
                            }
                        }
                        }
                    }
                }
            }
            if last_client_rx.elapsed() >= Duration::from_secs(6) {
                info!("Client keepalive timeout (6s); ending session and detaching VDD");
                break 'session;
            }

            let acq_t0 = Instant::now();
            match capture.acquire_frame(16) {
                Ok(Some((dev, tex, w, h))) => {
                    stat_acq_us += acq_t0.elapsed().as_micros();
                    if !first_capture_logged {
                        first_capture_logged = true;
                        info!("First DXGI frame captured: {w}x{h}");
                    }
                    if encoder.is_null() {
                        encoder = unsafe {
                            aether_encoder_create(
                                dev,
                                w,
                                h,
                                target_fps,
                                negotiated.initial_bitrate_kbps,
                                aether_codec,
                                false,
                            )
                        };
                        if encoder.is_null() {
                            warn!("Failed to initialize hardware encoder for {w}x{h}");
                            capture.release_frame();
                            break 'session;
                        }
                        info!("Hardware encoder initialized: {w}x{h}@{target_fps}fps ({:?})", negotiated.codec);
                    }
                    let now = Instant::now();
                    if now + Duration::from_millis(2) < next_frame_due && !force_idr_pending && frame_seq > 2 {
                        capture.release_frame();
                        continue;
                    }
                    next_frame_due = (next_frame_due + frame_period).max(now);

                    let pts = start.elapsed().as_nanos() as i64 / 100;
                    let force_idr = frame_seq <= 2 || force_idr_pending;
                    if force_idr {
                        force_idr_pending = false;
                        last_forced_idr = Instant::now();
                    }
                    let enc_t0 = Instant::now();
                    let nbytes = unsafe {
                        aether_encoder_encode_d3d11(
                            encoder,
                            tex,
                            pts,
                            force_idr,
                            encoded_buf.as_mut_ptr(),
                            encoded_buf.len() as u32,
                        )
                    };
                    let enc_elapsed = enc_t0.elapsed().as_micros();
                    capture.release_frame();

                    if nbytes > 0 {
                        stat_enc_us += enc_elapsed;
                        let frame_slice = &encoded_buf[..nbytes as usize];
                        let num_chunks = frame_slice.len().div_ceil(MAX_CHUNK_PAYLOAD).clamp(1, 255);
                        if !first_encoded_logged {
                            first_encoded_logged = true;
                            let preview: String = frame_slice.iter().take(12).map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
                            info!("First encoded frame: seq={frame_seq}, bytes={nbytes}, idr={force_idr}, chunks={num_chunks}, head=[{preview}]");
                        } else if force_idr {
                            info!("TX IDR keyframe: seq={frame_seq}, bytes={nbytes}, chunks={num_chunks}");
                        }
                        if video_tx.try_send((frame_seq, force_idr, frame_slice.to_vec())).is_ok() {
                            stat_frames += 1;
                            frame_seq = frame_seq.wrapping_add(1);
                        }
                    } else {
                        stat_enc_zero += 1;
                    }
                }
                Ok(None) => {
                    stat_capture_none += 1;
                }
                Err(e) => {
                    warn!("DXGI capture error ({e}), ending stream");
                    break;
                }
            }
            if stat_timer.elapsed() >= Duration::from_secs(2) {
                if vdd_id > 0 {
                    unsafe { aether_vdd_ping() };
                }
                if stat_frames > 0 {
                    let bytes_sent = stat_bytes_atomic.swap(0, Ordering::Relaxed);
                    let net_us = stat_net_us_atomic.swap(0, Ordering::Relaxed);
                    let secs = stat_timer.elapsed().as_secs_f32();
                    let fps = stat_frames as f32 / secs;
                    let mbps = (bytes_sent as f32 * 8.0) / (secs * 1_000_000.0);
                    let enc_ms = (stat_enc_us as f32 / stat_frames as f32) / 1000.0;
                    let acq_ms = (stat_acq_us as f32 / stat_frames as f32) / 1000.0;
                    let net_ms = (net_us as f32 / stat_frames as f32) / 1000.0;
                    info!("Host perf (direct P2P -> {peer}): fps={fps:.1}, bitrate={mbps:.2} Mbps, acq_avg={acq_ms:.2} ms, enc_avg={enc_ms:.2} ms, fec+net_avg={net_ms:.2} ms, dxgi_none={stat_capture_none}, enc_zero={stat_enc_zero}");
                } else {
                    stat_bytes_atomic.store(0, Ordering::Relaxed);
                    stat_net_us_atomic.store(0, Ordering::Relaxed);
                    info!("Host idle (0 frames sent in 2s): dxgi_none={stat_capture_none}, enc_zero={stat_enc_zero}");
                }
                stat_timer = Instant::now();
                stat_frames = 0;
                stat_enc_us = 0;
                stat_acq_us = 0;
                stat_capture_none = 0;
                stat_enc_zero = 0;
            }
        }

        drop(video_tx);
        let _ = video_tx_task.await;
        audio_stop.store(true, Ordering::Relaxed);
        let _ = audio_task.await;
        if !encoder.is_null() {
            unsafe { aether_encoder_destroy(encoder) };
        }
        if vdd_id > 0 {
            unsafe {
                aether_input_reset_display_rect();
                aether_vdd_detach(vdd_id as u32);
            };
        }
        pending_handshake = reconnect_pkt;
        info!("Session ended; waiting for next Aether client...");
    }
}

unsafe fn inject_event(ev: &InputEvent) {
    match *ev {
        InputEvent::MouseMoveRelative { dx, dy } => aether_input_mouse_rel(dx, dy),
        InputEvent::MouseMoveAbsolute { x_norm, y_norm } => aether_input_mouse_abs(x_norm, y_norm),
        InputEvent::Touch {
            pointer_id,
            x_norm,
            y_norm,
            phase,
        } => aether_input_touch(pointer_id, x_norm, y_norm, phase),
        InputEvent::MouseButton { button, pressed } => aether_input_mouse_button(button, pressed),
        InputEvent::MouseWheel { delta_x, delta_y } => aether_input_mouse_wheel(delta_x, delta_y),
        InputEvent::KeyScancode {
            scancode,
            extended,
            pressed,
        } => aether_input_key_scancode(scancode, extended, pressed),
        _ => {}
    }
}
