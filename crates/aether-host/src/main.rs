use aether_host::permissions::PermissionGate;
use aether_nat::mdns::{send_lan_beacon, LanBeacon};
use aether_proto::{
    encode_packet, negotiate_stream_config, AetherKeypair, ClientPermissions,
    DecoderCapabilities, FecEncoder, HandshakeSession, InputEvent, PacketHeader, PacketType,
    VideoCodec,
};
use aether_win_native::{
    aether_encoder_create, aether_encoder_destroy, aether_encoder_encode_d3d11,
    aether_encoder_is_supported, aether_input_init, aether_input_key_scancode,
    aether_input_mouse_abs, aether_input_mouse_button, aether_input_mouse_rel,
    aether_input_mouse_wheel, aether_input_shutdown, AetherCodec, AudioLoopback, DxgiCapture,
};
use std::net::SocketAddr;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tracing::{info, warn};

const MAX_SHARD_BYTES: usize = 1150;
const MAX_DATA_SHARDS: usize = 200;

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
    let sock_ref = socket2::SockRef::from(&std_sock);
    let _ = sock_ref.set_send_buffer_size(4 * 1024 * 1024);
    let _ = sock_ref.set_recv_buffer_size(4 * 1024 * 1024);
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
    let mut buf = vec![0u8; 65536];

    loop {
        // Wait for HandshakeInit from an Aether Client
        let (len, peer) = sock.recv_from(&mut buf).await?;
        let Ok((hdr, payload)) = PacketHeader::decode(&buf[..len]) else {
            continue;
        };
        if hdr.packet_type != PacketType::HandshakeInit {
            continue;
        }
        let session_id = hdr.session_id;
        info!("Incoming Aether HandshakeInit from {peer} (session={session_id})");

        let mut hs = HandshakeSession::new_responder(&host_kp)?;
        let caps_bytes = hs.read_message(payload)?;
        let client_caps: DecoderCapabilities = serde_json::from_slice(&caps_bytes)?;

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
        let negotiated = negotiate_stream_config(&client_caps, &host_codecs, true, false, 40_000);
        info!("Negotiated stream config: {negotiated:?}");

        let m2 = hs.write_message(&serde_json::to_vec(&negotiated)?)?;
        let resp = encode_packet(&PacketHeader::new(PacketType::HandshakeResp, session_id, 1), &m2);
        sock.send_to(&resp, peer).await?;

        // Wait for HandshakeFin
        let (len3, peer3) = sock.recv_from(&mut buf).await?;
        if peer3 != peer {
            continue;
        }
        let (hdr3, payload3) = PacketHeader::decode(&buf[..len3])?;
        if hdr3.packet_type != PacketType::HandshakeFin {
            continue;
        }
        let _ = hs.read_message(payload3)?;
        let (cipher, _) = hs.into_transport()?;
        let cipher = Arc::new(cipher);
        info!("Noise_XX session established with {peer}");

        let gate = PermissionGate::new(ClientPermissions::OWNER_FULL);
        let pkt_seq = Arc::new(AtomicU32::new(1));
        let audio_stop = Arc::new(AtomicBool::new(false));

        // Spawn WASAPI loopback audio streaming task (48kHz stereo i16, 240 frames = 5ms per UDP packet)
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
                let sample_rate = loopback.sample_rate();
                let mut pcm = vec![0i16; 2048 * 2]; // large enough for full WASAPI packet (never truncate)
                while !stop.load(Ordering::Relaxed) {
                    let frames = loopback.read_i16(&mut pcm);
                    if frames > 0 {
                        let total_samples = (frames as usize) * 2;
                        for chunk in pcm[..total_samples].chunks(240 * 2) {
                            let mut payload = Vec::with_capacity(4 + chunk.len() * 2);
                            payload.extend_from_slice(&sample_rate.to_le_bytes());
                            for &s in chunk {
                                payload.extend_from_slice(&s.to_le_bytes());
                            }
                            let seq = pkt_seq.fetch_add(1, Ordering::Relaxed);
                            if let Ok(ct) = cipher.encrypt_with_nonce(seq as u64, &payload) {
                                let pkt = encode_packet(
                                    &PacketHeader::new(PacketType::AudioFrame, session_id, seq),
                                    &ct,
                                );
                                let _ = sock.send_to(&pkt, peer).await;
                            }
                        }
                    } else {
                        tokio::time::sleep(Duration::from_millis(2)).await;
                    }
                }
            })
        };

        let Some(mut capture) = DxgiCapture::new(0) else {
            warn!("DXGI Desktop Duplication unavailable in this session");
            continue;
        };

        let mut encoder: *mut aether_win_native::AetherEncoderCtx = std::ptr::null_mut();
        let mut encoded_buf = vec![0u8; 2 * 1024 * 1024];
        let mut frame_seq = 1u32;
        let start = Instant::now();
        let mut stat_timer = Instant::now();
        let mut stat_frames = 0u64;
        let mut stat_bytes = 0u64;
        let mut stat_enc_us = 0u128;
        let mut stat_net_us = 0u128;
        let aether_codec = match negotiated.codec {
            VideoCodec::Av1 => AetherCodec::Av1,
            VideoCodec::Hevc => AetherCodec::Hevc,
            VideoCodec::H264 => AetherCodec::H264,
        };

        loop {
            // Non-blocking drain of incoming InputState / Feedback packets
            while let Ok((ilen, _)) = sock.try_recv_from(&mut buf) {
                if let Ok((ihdr, ipayload)) = PacketHeader::decode(&buf[..ilen]) {
                    if ihdr.session_id == session_id && ihdr.packet_type == PacketType::InputState {
                        if let Ok(pt) = cipher.decrypt_with_nonce(ihdr.sequence as u64, ipayload) {
                            if let Ok(ev) = serde_json::from_slice::<InputEvent>(&pt) {
                                if gate.allow_input(&ev) {
                                    unsafe { inject_event(&ev) };
                                }
                            }
                        }
                    }
                }
            }

            match capture.acquire_frame(16) {
                Ok(Some((dev, tex, w, h))) => {
                    if encoder.is_null() {
                        encoder = unsafe {
                            aether_encoder_create(
                                dev,
                                w,
                                h,
                                120,
                                negotiated.initial_bitrate_kbps,
                                aether_codec,
                                false,
                            )
                        };
                        if encoder.is_null() {
                            warn!("Failed to initialize hardware encoder for {w}x{h}");
                            capture.release_frame();
                            break;
                        }
                        info!("Hardware encoder initialized: {w}x{h} ({:?})", negotiated.codec);
                    }

                    let pts = start.elapsed().as_nanos() as i64 / 100;
                    let force_idr = frame_seq <= 2;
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
                        let net_t0 = Instant::now();
                        let frame_slice = &encoded_buf[..nbytes as usize];
                        let data_shards = (frame_slice.len() + 4)
                            .div_ceil(MAX_SHARD_BYTES)
                            .clamp(1, MAX_DATA_SHARDS);
                        let parity_shards = (data_shards / 5).clamp(2, 48);
                        let fec = FecEncoder::new(data_shards, parity_shards)?;
                        let shards = fec.encode_frame(frame_slice)?;
                        for (shard_idx, shard) in shards.into_iter().enumerate() {
                            let mut frame_pkt = Vec::with_capacity(7 + shard.len());
                            frame_pkt.extend_from_slice(&frame_seq.to_be_bytes());
                            frame_pkt.push(shard_idx as u8);
                            frame_pkt.push(data_shards as u8);
                            frame_pkt.push(parity_shards as u8);
                            frame_pkt.extend_from_slice(&shard);

                            let seq = pkt_seq.fetch_add(1, Ordering::Relaxed);
                            let ct = cipher.encrypt_with_nonce(seq as u64, &frame_pkt)?;
                            let pkt = encode_packet(
                                &PacketHeader::new(PacketType::VideoShard, session_id, seq),
                                &ct,
                            );
                            stat_bytes += pkt.len() as u64;
                            let _ = sock.send_to(&pkt, peer).await;
                            if shard_idx % 32 == 31 {
                                tokio::task::yield_now().await;
                            }
                        }
                        stat_net_us += net_t0.elapsed().as_micros();
                        stat_frames += 1;
                        frame_seq = frame_seq.wrapping_add(1);
                    }
                    if stat_timer.elapsed() >= Duration::from_secs(2) && stat_frames > 0 {
                        let secs = stat_timer.elapsed().as_secs_f32();
                        let fps = stat_frames as f32 / secs;
                        let mbps = (stat_bytes as f32 * 8.0) / (secs * 1_000_000.0);
                        let enc_ms = (stat_enc_us as f32 / stat_frames as f32) / 1000.0;
                        let net_ms = (stat_net_us as f32 / stat_frames as f32) / 1000.0;
                        info!("Host perf: fps={fps:.1}, bitrate={mbps:.2} Mbps, enc_avg={enc_ms:.2} ms, fec+net_avg={net_ms:.2} ms");
                        stat_timer = Instant::now();
                        stat_frames = 0;
                        stat_bytes = 0;
                        stat_enc_us = 0;
                        stat_net_us = 0;
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    warn!("DXGI capture error ({e}), ending stream");
                    break;
                }
            }
        }

        audio_stop.store(true, Ordering::Relaxed);
        let _ = audio_task.await;
        if !encoder.is_null() {
            unsafe { aether_encoder_destroy(encoder) };
        }
        info!("Session ended; waiting for next Aether client...");
    }

    unsafe { aether_input_shutdown() };
    Ok(())
}

unsafe fn inject_event(ev: &InputEvent) {
    match *ev {
        InputEvent::MouseMoveRelative { dx, dy } => aether_input_mouse_rel(dx, dy),
        InputEvent::MouseMoveAbsolute { x_norm, y_norm } => aether_input_mouse_abs(x_norm, y_norm),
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
