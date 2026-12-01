use aether_nat::mdns::discover_lan_host;
use aether_proto::{
    encode_packet, AetherKeypair, DecoderCapabilities, FecDecoder, HandshakeSession, InputEvent,
    NegotiatedStreamConfig, PacketHeader, PacketType, VideoCodec,
};
use aether_win_native::{aether_decoder_is_supported, AetherCodec, AudioPlayer, NativeRenderer};
use std::collections::HashMap;
use std::net::SocketAddr;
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

    let host_addr: SocketAddr = match std::env::args().nth(1) {
        Some(arg) => arg.parse()?,
        None => {
            info!("No host IP specified; listening for Aether LAN beacon...");
            let (beacon, addr) = discover_lan_host(Duration::from_secs(10)).await?;
            info!("Discovered Aether Host '{}' at {addr}", beacon.device_name);
            addr
        }
    };

    let std_sock = std::net::UdpSocket::bind("0.0.0.0:0")?;
    std_sock.set_nonblocking(true)?;
    let sock_ref = socket2::SockRef::from(&std_sock);
    let _ = sock_ref.set_recv_buffer_size(4 * 1024 * 1024);
    let _ = sock_ref.set_send_buffer_size(4 * 1024 * 1024);
    let sock = UdpSocket::from_std(std_sock)?;
    let client_kp = AetherKeypair::generate()?;
    let session_id: u32 = rand::random();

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

    let caps = DecoderCapabilities {
        hw_codecs,
        supports_10bit: true,
        supports_hdr: false,
        supports_444: true,
        max_width: 2560,
        max_height: 1440,
        max_fps: 144,
    };

    let mut hs = HandshakeSession::new_initiator(&client_kp)?;
    let m1 = hs.write_message(&serde_json::to_vec(&caps)?)?;
    sock.send_to(
        &encode_packet(&PacketHeader::new(PacketType::HandshakeInit, session_id, 1), &m1),
        host_addr,
    )
    .await?;

    let mut buf = vec![0u8; 65536];
    let (len, _) = sock.recv_from(&mut buf).await?;
    let (hdr, payload) = PacketHeader::decode(&buf[..len])?;
    if hdr.packet_type != PacketType::HandshakeResp {
        anyhow::bail!("unexpected handshake packet");
    }
    let neg_bytes = hs.read_message(payload)?;
    let negotiated: NegotiatedStreamConfig = serde_json::from_slice(&neg_bytes)?;
    info!("Host negotiated stream: {negotiated:?}");

    let m3 = hs.write_message(b"aether-client-ready")?;
    sock.send_to(
        &encode_packet(&PacketHeader::new(PacketType::HandshakeFin, session_id, 2), &m3),
        host_addr,
    )
    .await?;
    let (mut cipher, _) = hs.into_transport()?;

    let codec = match negotiated.codec {
        VideoCodec::Av1 => AetherCodec::Av1,
        VideoCodec::Hevc => AetherCodec::Hevc,
        VideoCodec::H264 => AetherCodec::H264,
    };
    let mut renderer = NativeRenderer::new("Aether Stream (LAN)", 1280, 720, codec)
        .ok_or_else(|| anyhow::anyhow!("failed to create NativeRenderer"))?;
    let mut audio_player: Option<AudioPlayer> = None;
    let mut last_audio_seq = 0u32;
    let mut frame_shards: HashMap<u32, FrameBuffer> = HashMap::new();
    let mut last_stat = std::time::Instant::now();
    let mut frames_decoded = 0u64;
    let mut prev_frames = 0u64;
    let mut last_completed_frame_id = 0u32;
    let mut dropped_frames = 0u64;
    let mut decrypt_errors = 0u64;
    let mut fec_us = 0u128;
    let mut dec_us = 0u128;
    let mut window_frames = 0u64;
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
                        last_audio_seq = rhdr.sequence;
                        if let Ok(pt) = cipher.decrypt_with_nonce(rhdr.sequence as u64, rpayload) {
                            if pt.len() > 4 && (pt.len() - 4) % 2 == 0 {
                                let sample_rate = u32::from_le_bytes([pt[0], pt[1], pt[2], pt[3]]);
                                if audio_player.is_none() {
                                    audio_player = AudioPlayer::new(sample_rate, 2);
                                }
                                if let Some(ref mut player) = audio_player {
                                    let samples: Vec<i16> = pt[4..]
                                        .chunks_exact(2)
                                        .map(|c| i16::from_le_bytes([c[0], c[1]]))
                                        .collect();
                                    player.write_i16(&samples);
                                }
                            }
                        }
                    }
                } else if rhdr.session_id == session_id && rhdr.packet_type == PacketType::VideoShard {
                    match cipher.decrypt_with_nonce(rhdr.sequence as u64, rpayload) {
                        Ok(pt) if pt.len() > 7 => {
                            let frame_id = u32::from_be_bytes([pt[0], pt[1], pt[2], pt[3]]);
                            let shard_idx = pt[4] as usize;
                            let data_shards = pt[5] as usize;
                            let parity_shards = pt[6] as usize;
                            let total_shards = data_shards + parity_shards;
                            if frame_id > last_completed_frame_id && data_shards > 0 && shard_idx < total_shards {
                                let entry = frame_shards.entry(frame_id).or_insert_with(|| FrameBuffer {
                                    data_shards,
                                    parity_shards,
                                    shards: vec![None; total_shards],
                                });
                                if entry.shards.len() == total_shards {
                                    entry.shards[shard_idx] = Some(pt[7..].to_vec());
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

    warn!("Aether client window closed");
    Ok(())
}
