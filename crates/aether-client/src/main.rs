use aether_nat::mdns::discover_lan_host;
use aether_nat::signaling_client::{SignalMsg, SignalingClient};
use aether_nat::stun::PeerNetworkProfile;
use aether_nat::{profile_nat, punch_udp_hole_adaptive};
use aether_proto::{
    encode_packet, AetherKeypair, ControllerKind, DecoderCapabilities, FecDecoder, FeedbackPacket,
    GamepadState, HandshakeSession, InputEvent, NegotiatedStreamConfig, OpusAudioDecoder,
    PacketHeader, PacketType, VideoCodec,
};
use aether_win_native::{
    aether_client_gamepad_rumble, aether_client_screen_size, aether_decoder_is_supported,
    AetherCodec, AudioPlayer, NativeRenderer,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;
use tracing::{info, warn};

struct FrameBuffer {
    data_shards: usize,
    parity_shards: usize,
    shards: Vec<Option<Vec<u8>>>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()))
        .init();

    let std_sock = std::net::UdpSocket::bind("0.0.0.0:0")?;
    std_sock.set_nonblocking(true)?;
    let sock_ref = socket2::SockRef::from(&std_sock);
    let _ = sock_ref.set_recv_buffer_size(4 * 1024 * 1024);
    let _ = sock_ref.set_send_buffer_size(4 * 1024 * 1024);
    let sock = Arc::new(UdpSocket::from_std(std_sock)?);
    let client_kp = AetherKeypair::generate()?;
    let session_id: u32 = rand::random();

    let host_addr: SocketAddr = if let Ok(signal_url) = std::env::args()
        .nth(1)
        .filter(|s| s.starts_with("ws://") || s.starts_with("wss://"))
        .ok_or(())
        .or_else(|_| std::env::var("AETHER_SIGNAL_URL").map_err(|_| ()))
    {
        let stun_addr: SocketAddr = std::env::var("AETHER_STUN_ADDR")
            .unwrap_or_else(|_| "35.211.102.215:3478".into())
            .parse()?;
        let token = std::env::var("AETHER_GOOGLE_TOKEN").unwrap_or_else(|_| "dev:owner".into());
        let dev_id = std::env::var("AETHER_DEVICE_ID").unwrap_or_else(|_| "aether-win-client".into());
        let target_id = std::env::var("AETHER_TARGET_DEVICE").unwrap_or_else(|_| "aether-win-host".into());
        let invite_code = std::env::var("AETHER_INVITE_CODE").ok();

        let (mut sig, sub, _) = SignalingClient::connect_and_register(
            &signal_url,
            &token,
            &dev_id,
            "Aether-Windows-Client",
            false,
            &B64.encode(&client_kp.public),
        )
        .await?;
        info!("Registered on GCP signaling as sub={sub}, gathering ICE candidates...");
        let my_profile = profile_nat(&sock, stun_addr).await;
        sig.send(&SignalMsg::ConnectRequest {
            target_device_id: target_id,
            invite_code,
            session_id,
            candidates: my_profile.candidates.clone(),
            profile: Some(my_profile.clone()),
        })
        .await?;

        let (remote_cands, remote_profile_opt) = loop {
            match sig.recv().await? {
                SignalMsg::ConnectAnswer { accepted: true, candidates, profile, .. } => break (candidates, profile),
                SignalMsg::ConnectAnswer { accepted: false, .. } => anyhow::bail!("host rejected connection"),
                SignalMsg::Error { message } => anyhow::bail!("signaling error: {message}"),
                _ => {}
            }
        };
        let remote_profile = remote_profile_opt
            .unwrap_or_else(|| PeerNetworkProfile::from_candidates(remote_cands));
        info!("P2P punching UDP hole to host ({:?})...", remote_profile.nat_type);
        punch_udp_hole_adaptive(Arc::clone(&sock), &my_profile, &remote_profile, session_id, Duration::from_secs(6)).await?
    } else {
        match std::env::args().nth(1) {
            Some(arg) => arg.parse()?,
            None => {
                info!("No host IP specified; listening for Aether LAN beacon...");
                let (beacon, addr) = discover_lan_host(Duration::from_secs(10)).await?;
                info!("Discovered Aether Host '{}' at {addr}", beacon.device_name);
                addr
            }
        }
    };

    let mut hw_codecs = Vec::new();
    unsafe {
        if aether_decoder_is_supported(AetherCodec::Av1) {
            hw_codecs.push(VideoCodec::Av1);
        }
        if aether_decoder_is_supported(AetherCodec::Hevc) {
            hw_codecs.push(VideoCodec::Hevc);
        }
        if aether_decoder_is_supported(AetherCodec::H264) {
            hw_codecs.push(VideoCodec::H264);
        }
    }
    if hw_codecs.is_empty() {
        hw_codecs.push(VideoCodec::H264);
    }
    info!("Client supported HW decoders: {hw_codecs:?}");

    let mut scr_w = 1920u32;
    let mut scr_h = 1080u32;
    unsafe { aether_client_screen_size(&mut scr_w, &mut scr_h) };
    if scr_w == 0 || scr_h == 0 {
        scr_w = 1920;
        scr_h = 1080;
    }

    let caps = DecoderCapabilities {
        hw_codecs,
        supports_10bit: true,
        supports_hdr: false,
        supports_444: true,
        max_width: scr_w,
        max_height: scr_h,
        max_fps: 120,
        use_vdd: true,
    };

    let mut hs = HandshakeSession::new_initiator(&client_kp)?;
    let m1 = hs.write_message(&serde_json::to_vec(&caps)?)?;
    let mut buf = vec![0u8; 65536];
    let neg_bytes = loop {
        sock.send_to(
            &encode_packet(&PacketHeader::new(PacketType::HandshakeInit, session_id, 1), &m1),
            host_addr,
        )
        .await?;

        match tokio::time::timeout(Duration::from_secs(2), sock.recv_from(&mut buf)).await {
            Ok(Ok((len, _))) => {
                if let Ok((hdr, payload)) = PacketHeader::decode(&buf[..len]) {
                    if hdr.packet_type == PacketType::HandshakeResp {
                        break hs.read_message(payload)?;
                    }
                }
            }
            _ => {
                warn!("Host {host_addr} not responding yet; retrying in 2s...");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    };
    let negotiated: NegotiatedStreamConfig = serde_json::from_slice(&neg_bytes)?;
    info!("Host negotiated stream: {negotiated:?}");

    let m3 = hs.write_message(b"aether-client-ready")?;
    sock.send_to(
        &encode_packet(&PacketHeader::new(PacketType::HandshakeFin, session_id, 2), &m3),
        host_addr,
    )
    .await?;
    let (cipher, _) = hs.into_transport()?;

    let codec = match negotiated.codec {
        VideoCodec::Av1 => AetherCodec::Av1,
        VideoCodec::Hevc => AetherCodec::Hevc,
        VideoCodec::H264 => AetherCodec::H264,
    };
    let mut renderer = NativeRenderer::new("Aether Stream (LAN)", 1280, 720, codec)
        .ok_or_else(|| anyhow::anyhow!("failed to create NativeRenderer"))?;
    let mut audio_player: Option<AudioPlayer> = None;
    let mut opus_dec = OpusAudioDecoder::new().ok();
    let mut opus_pcm = vec![0i16; 480 * 2];
    let mut last_audio_seq = 0u32;
    let mut frame_shards: HashMap<u32, FrameBuffer> = HashMap::new();
    let mut last_stat = std::time::Instant::now();
    let mut frames_decoded = 0u64;
    let mut prev_frames = 0u64;
    let mut last_completed_frame_id = 0u32;
    let mut dropped_frames = 0u64;
    let mut prev_dropped = 0u64;
    let mut decrypt_errors = 0u64;
    let mut fec_us = 0u128;
    let mut dec_us = 0u128;
    let mut window_frames = 0u64;
    let mut last_frame_arrival: Option<std::time::Instant> = None;
    let mut jitter_us_ema: f64 = 1_000.0;
    let mut input_seq = 1u32;

    loop {
        if !renderer.pump_events() {
            break;
        }
        while let Some(ev) = renderer.pop_input() {
            let proto_ev = match ev.kind {
                1 => Some(InputEvent::MouseMoveAbsolute {
                    x_norm: ev.x.clamp(0, 65535) as u16,
                    y_norm: ev.y.clamp(0, 65535) as u16,
                }),
                2 => Some(InputEvent::MouseMoveRelative { dx: ev.x, dy: ev.y }),
                3 => Some(InputEvent::MouseButton {
                    button: ev.button,
                    pressed: ev.pressed,
                }),
                4 => Some(InputEvent::MouseWheel {
                    delta_x: 0,
                    delta_y: ev.y as i16,
                }),
                5 => Some(InputEvent::KeyScancode {
                    scancode: ev.scancode,
                    extended: ev.extended,
                    pressed: ev.pressed,
                }),
                6 => Some(InputEvent::Gamepad(GamepadState {
                    player_index: 0,
                    kind: ControllerKind::Xbox360,
                    buttons: ev.gp_buttons,
                    left_trigger: ev.gp_lt,
                    right_trigger: ev.gp_rt,
                    thumb_lx: ev.gp_lx,
                    thumb_ly: ev.gp_ly,
                    thumb_rx: ev.gp_rx,
                    thumb_ry: ev.gp_ry,
                    share_pressed: false,
                })),
                _ => None,
            };
            if let Some(pev) = proto_ev {
                if let Ok(json) = serde_json::to_vec(&pev) {
                    if let Ok(ct) = cipher.encrypt_with_nonce(input_seq as u64, &json) {
                        let pkt = encode_packet(
                            &PacketHeader::new(PacketType::InputState, session_id, input_seq),
                            &ct,
                        );
                        input_seq = input_seq.wrapping_add(1);
                        let _ = sock.send_to(&pkt, host_addr).await;
                    }
                }
            }
        }
        // Wait up to 8ms for the next UDP packet (wakes immediately on packet arrival)
        let first_pkt = tokio::time::timeout(Duration::from_millis(8), sock.recv_from(&mut buf)).await;
        let mut pending = Vec::new();
        if let Ok(Ok((rlen, _))) = first_pkt {
            pending.push(buf[..rlen].to_vec());
            while let Ok((rlen, _)) = sock.try_recv_from(&mut buf) {
                pending.push(buf[..rlen].to_vec());
            }
        }

        for raw in pending {
            if let Ok((rhdr, rpayload)) = PacketHeader::decode(&raw) {
                if rhdr.session_id == session_id && rhdr.packet_type == PacketType::AudioFrame {
                    if rhdr.sequence > last_audio_seq {
                        let lost = last_audio_seq > 0 && rhdr.sequence > last_audio_seq + 1;
                        last_audio_seq = rhdr.sequence;
                        if let Ok(pt) = cipher.decrypt_with_nonce(rhdr.sequence as u64, rpayload) {
                            if pt.len() > 4 {
                                let sample_rate = u32::from_le_bytes([pt[0], pt[1], pt[2], pt[3]]);
                                if audio_player.is_none() {
                                    audio_player = AudioPlayer::new(sample_rate, 2);
                                }
                                if let (Some(ref mut player), Some(ref mut dec)) =
                                    (&mut audio_player, &mut opus_dec)
                                {
                                    if lost {
                                        if let Ok(plc_frames) = dec.decode(&[], &mut opus_pcm, true) {
                                            player.write_i16(&opus_pcm[..plc_frames * 2]);
                                        }
                                    }
                                    if let Ok(frames) = dec.decode(&pt[4..], &mut opus_pcm, false) {
                                        player.write_i16(&opus_pcm[..frames * 2]);
                                    }
                                }
                            }
                        }
                    }
                } else if rhdr.session_id == session_id && rhdr.packet_type == PacketType::RumbleFeedback {
                    if let Ok(pt) = cipher.decrypt_with_nonce(rhdr.sequence as u64, rpayload) {
                        if pt.len() == 5 {
                            let player_idx = pt[0];
                            let left = (pt[1] as u16) * 257;
                            let right = (pt[2] as u16) * 257;
                            unsafe { aether_client_gamepad_rumble(player_idx, left, right) };
                        }
                    }
                } else if rhdr.session_id == session_id && rhdr.packet_type == PacketType::VideoShard {
                    match cipher.decrypt_with_nonce(rhdr.sequence as u64, rpayload) {
                        Ok(pt) if pt.len() > 9 => {
                            let frame_id = u32::from_be_bytes([pt[0], pt[1], pt[2], pt[3]]);
                            let _chunk_idx = pt[4];
                            let _num_chunks = pt[5];
                            let shard_idx = pt[6] as usize;
                            let data_shards = pt[7] as usize;
                            let parity_shards = pt[8] as usize;
                            let total_shards = data_shards + parity_shards;
                            if frame_id > last_completed_frame_id && data_shards > 0 && shard_idx < total_shards {
                                let entry = frame_shards.entry(frame_id).or_insert_with(|| FrameBuffer {
                                    data_shards,
                                    parity_shards,
                                    shards: vec![None; total_shards],
                                });
                                if entry.shards.len() == total_shards {
                                    entry.shards[shard_idx] = Some(pt[9..].to_vec());
                                    let received_count = entry.shards.iter().filter(|s| s.is_some()).count();
                                    if received_count >= entry.data_shards {
                                        let fb = frame_shards.remove(&frame_id).unwrap();
                                        last_completed_frame_id = frame_id;
                                        let t_fec = std::time::Instant::now();
                                        if let Ok(fec) = FecDecoder::new(fb.data_shards, fb.parity_shards) {
                                            if let Ok(frame_bytes) = fec.decode_frame(fb.shards) {
                                                fec_us += t_fec.elapsed().as_micros();
                                                let t_dec = std::time::Instant::now();
                                                renderer.present_frame(&frame_bytes);
                                                dec_us += t_dec.elapsed().as_micros();
                                                let now_arr = std::time::Instant::now();
                                                if let Some(prev_arr) = last_frame_arrival {
                                                    let delta_us = now_arr.duration_since(prev_arr).as_micros() as f64;
                                                    if delta_us < 100_000.0 {
                                                        let diff = (delta_us - 16_667.0).abs();
                                                        jitter_us_ema += (diff - jitter_us_ema) / 16.0;
                                                    }
                                                }
                                                last_frame_arrival = Some(now_arr);
                                                frames_decoded += 1;
                                                window_frames += 1;
                                            }
                                        }
                                        let before = frame_shards.len();
                                        frame_shards.retain(|&id, _| id > frame_id);
                                        dropped_frames += (before - frame_shards.len()) as u64;
                                    }
                                }
                            }
                        }
                        Err(_) => {
                            decrypt_errors += 1;
                        }
                        _ => {}
                    }
                }
            }
        }
        if last_stat.elapsed() >= Duration::from_secs(2) {
            // Send keepalive Ping + ABR FeedbackPacket
            let ping_pkt = encode_packet(&PacketHeader::new(PacketType::Ping, session_id, input_seq), b"KA");
            input_seq = input_seq.wrapping_add(1);
            let _ = sock.send_to(&ping_pkt, host_addr).await;

            let window_decoded = frames_decoded - prev_frames;
            let window_dropped = dropped_frames.saturating_sub(prev_dropped);
            prev_dropped = dropped_frames;
            let total_win = window_decoded + window_dropped;
            let loss_ppm = if total_win > 0 {
                ((window_dropped * 1_000_000) / total_win.max(1)) as u32
            } else {
                0
            };
            let fb = FeedbackPacket {
                rtt_us: 10_000,
                jitter_us: (jitter_us_ema.round() as u32).min(200_000),
                loss_rate_ppm: loss_ppm,
                last_good_frame_id: last_completed_frame_id,
            };
            if let Ok(fb_json) = serde_json::to_vec(&fb) {
                if let Ok(ct) = cipher.encrypt_with_nonce(input_seq as u64, &fb_json) {
                    let fb_pkt = encode_packet(
                        &PacketHeader::new(PacketType::Feedback, session_id, input_seq),
                        &ct,
                    );
                    input_seq = input_seq.wrapping_add(1);
                    let _ = sock.send_to(&fb_pkt, host_addr).await;
                }
            }

            let secs = last_stat.elapsed().as_secs_f32();
            let fps = (frames_decoded - prev_frames) as f32 / secs;
            let fec_ms = if window_frames > 0 { (fec_us as f32 / window_frames as f32) / 1000.0 } else { 0.0 };
            let dec_ms = if window_frames > 0 { (dec_us as f32 / window_frames as f32) / 1000.0 } else { 0.0 };
            prev_frames = frames_decoded;
            info!("Client perf: fps={fps:.1}, fec_avg={fec_ms:.2} ms, dec+present_avg={dec_ms:.2} ms, dropped={dropped_frames}, decrypt_err={decrypt_errors}");
            last_stat = std::time::Instant::now();
            fec_us = 0;
            dec_us = 0;
            window_frames = 0;
        }
    }

    // Notify Host immediately so SudoMaker VDD is detached on disconnect
    let bye = encode_packet(&PacketHeader::new(PacketType::Disconnect, session_id, input_seq), b"BYE");
    for _ in 0..3 {
        let _ = sock.send_to(&bye, host_addr).await;
    }

    warn!("Aether client window closed");
    Ok(())
}
