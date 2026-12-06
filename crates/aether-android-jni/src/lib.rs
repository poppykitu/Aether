use aether_nat::signaling_client::{SignalMsg, SignalingClient};
use aether_nat::stun::PeerNetworkProfile;
use aether_nat::{profile_nat, punch_udp_hole_adaptive_multi, tune_low_latency_udp_socket};
use aether_proto::{
    encode_packet, AetherKeypair, ControllerKind, DecoderCapabilities, FecDecoder, FeedbackPacket,
    GamepadState, HandshakeSession, InputEvent, NegotiatedStreamConfig, PacketHeader, PacketType,
    VideoCodec,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jfloat, jint, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;

static SESSION_ACTIVE: AtomicBool = AtomicBool::new(false);
static FORCE_IDR_REQ: AtomicBool = AtomicBool::new(false);
static INPUT_TX: Mutex<Option<mpsc::UnboundedSender<InputEvent>>> = Mutex::new(None);

struct FrameBuffer {
    data_shards: usize,
    parity_shards: usize,
    shards: Vec<Option<Vec<u8>>>,
}

/// Parses hardware-only codec list from Android `MediaCodecList` (excluding `c2.android.*`)
/// and serializes `DecoderCapabilities` JSON for the `Noise_XX` handshake.
pub fn build_android_caps_json(
    has_hw_av1: bool,
    has_hw_hevc: bool,
    has_hw_h264: bool,
    supports_10bit: bool,
    supports_hdr: bool,
    max_width: u32,
    max_height: u32,
    max_fps: u32,
    use_vdd: bool,
) -> String {
    let mut hw_codecs = Vec::new();
    if has_hw_av1 {
        hw_codecs.push(VideoCodec::Av1);
    }
    if has_hw_hevc {
        hw_codecs.push(VideoCodec::Hevc);
    }
    if has_hw_h264 || hw_codecs.is_empty() {
        hw_codecs.push(VideoCodec::H264);
    }
    let caps = DecoderCapabilities {
        hw_codecs,
        supports_10bit,
        supports_hdr,
        supports_444: false,
        max_width,
        max_height,
        max_fps,
        use_vdd,
    };
    serde_json::to_string(&caps).unwrap_or_default()
}

fn jstr(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s)
        .map(|v| v.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_buildCapabilitiesJson<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    has_hw_av1: jboolean,
    has_hw_hevc: jboolean,
    has_hw_h264: jboolean,
    supports_10bit: jboolean,
    supports_hdr: jboolean,
    max_width: jint,
    max_height: jint,
    max_fps: jint,
    use_vdd: jboolean,
) -> jstring {
    let json = build_android_caps_json(
        has_hw_av1 != 0,
        has_hw_hevc != 0,
        has_hw_h264 != 0,
        supports_10bit != 0,
        supports_hdr != 0,
        max_width.max(640) as u32,
        max_height.max(480) as u32,
        max_fps.max(30) as u32,
        use_vdd != 0,
    );
    env.new_string(json).expect("alloc jstring").into_raw()
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeDiscoverDevices<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    signal_ws_url: JString<'local>,
    google_token: JString<'local>,
) -> jstring {
    let url = jstr(&mut env, &signal_ws_url);
    let token = jstr(&mut env, &google_token);
    let json = tokio::runtime::Runtime::new()
        .ok()
        .and_then(|rt| {
            rt.block_on(async move {
                let (_, _, devices) = SignalingClient::connect_and_register(
                    &url,
                    &token,
                    "aether-android-probe",
                    "Aether-Android",
                    false,
                    "",
                )
                .await
                .ok()?;
                serde_json::to_string(&devices).ok()
            })
        })
        .unwrap_or_else(|| "[]".to_string());
    env.new_string(json).expect("alloc jstring").into_raw()
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeStartSession<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    direct_host_ip: JString<'local>,
    signal_ws_url: JString<'local>,
    stun_addr_str: JString<'local>,
    google_token: JString<'local>,
    target_device_id: JString<'local>,
    invite_code: JString<'local>,
    caps_json: JString<'local>,
    callback: JObject<'local>,
) -> jboolean {
    let direct_ip = jstr(&mut env, &direct_host_ip);
    let signal_url = jstr(&mut env, &signal_ws_url);
    let stun_str = jstr(&mut env, &stun_addr_str);
    let token = jstr(&mut env, &google_token);
    let target_id = jstr(&mut env, &target_device_id);
    let invite = jstr(&mut env, &invite_code);
    let caps_raw = jstr(&mut env, &caps_json);

    let Ok(jvm) = env.get_java_vm() else {
        return JNI_FALSE;
    };
    let Ok(cb_ref) = env.new_global_ref(callback) else {
        return JNI_FALSE;
    };

    FORCE_IDR_REQ.store(false, Ordering::SeqCst);
    SESSION_ACTIVE.store(true, Ordering::SeqCst);

    let ok = match tokio::runtime::Runtime::new() {
        Ok(rt) => rt.block_on(run_android_session(
            &jvm,
            cb_ref.clone(),
            direct_ip,
            signal_url,
            stun_str,
            token,
            target_id,
            invite,
            caps_raw,
        )),
        Err(_) => Err(anyhow::anyhow!("tokio runtime init failed")),
    };

    if let Err(ref e) = ok {
        emit_log(&jvm, &cb_ref, &format!("ERROR: {e:#}"));
    }

    if let Ok(mut guard) = INPUT_TX.lock() {
        *guard = None;
    }
    SESSION_ACTIVE.store(false, Ordering::SeqCst);
    if ok.is_ok() { JNI_TRUE } else { JNI_FALSE }
}

fn emit_log(jvm: &jni::JavaVM, cb: &GlobalRef, msg: &str) {
    if let Ok(mut env) = jvm.attach_current_thread() {
        if let Ok(jmsg) = env.new_string(msg) {
            let _ = env.call_method(cb, "onLog", "(Ljava/lang/String;)V", &[JValue::Object(&jmsg)]);
        }
    }
}

async fn run_android_session(
    jvm: &jni::JavaVM,
    cb: GlobalRef,
    direct_ip: String,
    signal_url: String,
    stun_str: String,
    token: String,
    target_id: String,
    invite: String,
    caps_raw: String,
) -> anyhow::Result<()> {
    let std_sock = std::net::UdpSocket::bind("0.0.0.0:0")?;
    std_sock.set_nonblocking(true)?;
    tune_low_latency_udp_socket(&std_sock, 1024 * 1024, 2 * 1024 * 1024);
    let sock = Arc::new(UdpSocket::from_std(std_sock)?);
    let client_kp = AetherKeypair::generate()?;
    let session_id: u32 = rand::random();

    let (sock, host_addr): (Arc<UdpSocket>, SocketAddr) = if !direct_ip.trim().is_empty() {
        let addr_str = if direct_ip.contains(':') {
            direct_ip
        } else {
            format!("{direct_ip}:48000")
        };
        emit_log(jvm, &cb, &format!("Direct LAN target: {addr_str}"));
        (sock, addr_str.parse()?)
    } else {
        emit_log(jvm, &cb, &format!("Connecting signaling: {signal_url}"));
        let stun_addr: SocketAddr = stun_str.parse()?;
        let (mut sig, sub, _) = SignalingClient::connect_and_register(
            &signal_url,
            &token,
            "aether-android-client",
            "Aether-Android",
            false,
            &B64.encode(&client_kp.public),
        )
        .await?;
        emit_log(jvm, &cb, &format!("Signaling OK (sub={sub}). Multi-STUN profiling via {stun_addr}..."));
        let my_profile = profile_nat(&sock, stun_addr).await;
        emit_log(
            jvm,
            &cb,
            &format!(
                "Client NAT={:?} (ip={:?}, p1={:?}, p2={:?}, delta={}), cands={:?}",
                my_profile.nat_type, my_profile.public_ip, my_profile.port_1, my_profile.port_2, my_profile.delta, my_profile.candidates
            ),
        );
        sig.send(&SignalMsg::ConnectRequest {
            target_device_id: target_id.clone(),
            invite_code: if invite.trim().is_empty() { None } else { Some(invite) },
            session_id,
            candidates: my_profile.candidates.clone(),
            profile: Some(my_profile.clone()),
        })
        .await?;
        emit_log(jvm, &cb, &format!("Waiting ConnectAnswer from {target_id}..."));
        let (remote_cands, remote_profile_opt) = loop {
            match sig.recv().await? {
                SignalMsg::ConnectAnswer { accepted: true, candidates, profile, .. } => break (candidates, profile),
                SignalMsg::ConnectAnswer { accepted: false, .. } => anyhow::bail!("rejected"),
                SignalMsg::Error { message } => anyhow::bail!("{message}"),
                _ => {}
            }
        };
        let remote_profile = remote_profile_opt
            .unwrap_or_else(|| PeerNetworkProfile::from_candidates(remote_cands));
        emit_log(
            jvm,
            &cb,
            &format!(
                "Host NAT={:?} (ip={:?}, p1={:?}, p2={:?}, delta={}), cands={:?}. True P2P punching...",
                remote_profile.nat_type, remote_profile.public_ip, remote_profile.port_1, remote_profile.port_2, remote_profile.delta, remote_profile.candidates
            ),
        );
        let (winning_sock, punched) = punch_udp_hole_adaptive_multi(
            Arc::clone(&sock),
            &my_profile,
            &remote_profile,
            session_id,
            Duration::from_secs(6),
        )
        .await?;
        emit_log(
            jvm,
            &cb,
            &format!(
                "True P2P UDP punched: local={:?} -> remote={punched}",
                winning_sock.local_addr().ok()
            ),
        );
        (winning_sock, punched)
    };

    let caps: DecoderCapabilities = serde_json::from_str(&caps_raw)?;
    emit_log(jvm, &cb, &format!("Client caps: codecs={:?}, {}x{}@{}fps, 10bit={}", caps.hw_codecs, caps.max_width, caps.max_height, caps.max_fps, caps.supports_10bit));
    let mut hs = HandshakeSession::new_initiator(&client_kp)?;
    let m1 = hs.write_message(&serde_json::to_vec(&caps)?)?;
    let mut buf = vec![0u8; 65536];

    let mut hs_attempt = 0u32;
    let neg_bytes = loop {
        if !SESSION_ACTIVE.load(Ordering::SeqCst) {
            return Ok(());
        }
        hs_attempt += 1;
        let init_pkt = encode_packet(&PacketHeader::new(PacketType::HandshakeInit, session_id, 1), &m1);
        sock.send_to(&init_pkt, host_addr).await?;
        emit_log(jvm, &cb, &format!("TX HandshakeInit #{hs_attempt} ({}B, session={session_id}) -> {host_addr}", init_pkt.len()));

        let deadline = std::time::Instant::now() + Duration::from_millis(1200);
        let mut ignored_pkts = 0u32;
        let resp_opt = loop {
            let rem = deadline.saturating_duration_since(std::time::Instant::now());
            if rem.is_zero() {
                break None;
            }
            let Ok(Ok((len, from))) = tokio::time::timeout(rem, sock.recv_from(&mut buf)).await else {
                break None;
            };
            if let Ok((hdr, payload)) = PacketHeader::decode(&buf[..len]) {
                if hdr.packet_type == PacketType::HandshakeResp && hdr.session_id == session_id {
                    emit_log(jvm, &cb, &format!("RX HandshakeResp ({len}B from {from}, ignored_non_hs={ignored_pkts})"));
                    break Some(hs.read_message(payload)?);
                }
                ignored_pkts += 1;
            } else {
                ignored_pkts += 1;
            }
        };
        if let Some(bytes) = resp_opt {
            break bytes;
        }
        emit_log(jvm, &cb, &format!("HandshakeResp timeout (attempt #{hs_attempt}, ignored_pkts={ignored_pkts})"));
    };

    let negotiated: NegotiatedStreamConfig = serde_json::from_slice(&neg_bytes)?;
    let m3 = hs.write_message(b"aether-android-ready")?;
    let fin_pkt = encode_packet(&PacketHeader::new(PacketType::HandshakeFin, session_id, 2), &m3);
    sock.send_to(&fin_pkt, host_addr).await?;
    emit_log(jvm, &cb, &format!("TX HandshakeFin ({}B) -> {host_addr}", fin_pkt.len()));
    let (cipher, _) = hs.into_transport()?;
    emit_log(jvm, &cb, "Noise_XX transport established");

    let codec_id: i32 = match negotiated.codec {
        VideoCodec::Av1 => 0,
        VideoCodec::Hevc => 1,
        VideoCodec::H264 => 2,
    };
    if let Ok(mut jenv) = jvm.attach_current_thread() {
        let _ = jenv.call_method(
            &cb,
            "onNegotiated",
            "(III)V",
            &[
                JValue::Int(codec_id),
                JValue::Int(caps.max_width as i32),
                JValue::Int(caps.max_height as i32),
            ],
        );
        if jenv.exception_check().unwrap_or(false) {
            let _ = jenv.exception_clear();
            emit_log(jvm, &cb, "ERROR: Java exception in onNegotiated");
        }
    }
    emit_log(jvm, &cb, &format!("Negotiated {:?} ({}x{}@{}fps)", negotiated.codec, caps.max_width, caps.max_height, caps.max_fps));

    let (tx, mut rx) = mpsc::unbounded_channel::<InputEvent>();
    if let Ok(mut guard) = INPUT_TX.lock() {
        *guard = Some(tx);
    }

    let mut chunk_shards: HashMap<(u32, u8), FrameBuffer> = HashMap::new();
    let mut completed_chunks: HashMap<u32, Vec<Option<Vec<u8>>>> = HashMap::new();
    let mut last_completed_frame_id = 0u32;
    let mut input_seq = 1u32;
    let mut last_ka = std::time::Instant::now();
    let mut last_fb = std::time::Instant::now();
    let mut need_idr_req = false;
    let mut gap_warn_count = 0u64;
    let mut frames_win = 0u64;
    let mut dropped_win = 0u64;
    let mut rx_pkts_win = 0u64;
    let mut rx_shards_win = 0u64;
    let mut decrypt_err_win = 0u64;
    let mut fec_err_win = 0u64;
    let mut first_any_pkt_logged = false;
    let mut first_shard_logged = false;
    let mut first_frame_logged = false;

    emit_log(jvm, &cb, &format!("Entering RX loop (session={session_id}, host={host_addr})"));

    while SESSION_ACTIVE.load(Ordering::SeqCst) {
        while let Ok(ev) = rx.try_recv() {
            if let Ok(json) = serde_json::to_vec(&ev) {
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

        if let Ok(Ok((rlen, rfrom))) = tokio::time::timeout(Duration::from_millis(8), sock.recv_from(&mut buf)).await {
            let mut pkts = vec![(buf[..rlen].to_vec(), rfrom)];
            while let Ok((plen, pfrom)) = sock.try_recv_from(&mut buf) {
                pkts.push((buf[..plen].to_vec(), pfrom));
            }
            for (raw, from_addr) in pkts {
                rx_pkts_win += 1;
                if let Ok((rhdr, rpayload)) = PacketHeader::decode(&raw) {
                    if !first_any_pkt_logged {
                        first_any_pkt_logged = true;
                        emit_log(jvm, &cb, &format!("First UDP rx from {from_addr}: type={:?}, session={}, seq={}, len={}", rhdr.packet_type, rhdr.session_id, rhdr.sequence, raw.len()));
                    }
                    if rhdr.session_id == session_id && rhdr.packet_type == PacketType::VideoShard {
                        rx_shards_win += 1;
                        match cipher.decrypt_with_nonce(rhdr.sequence as u64, rpayload) {
                            Ok(pt) => {
                                if pt.len() > 9 {
                                    let frame_id = u32::from_be_bytes([pt[0], pt[1], pt[2], pt[3]]);
                                    let chunk_idx = pt[4];
                                    let num_chunks = pt[5] as usize;
                                    let shard_idx = pt[6] as usize;
                                    let data_shards = pt[7] as usize;
                                    let parity_shards = pt[8] as usize;
                                    let total_shards = data_shards + parity_shards;
                                    if !first_shard_logged {
                                        first_shard_logged = true;
                                        emit_log(jvm, &cb, &format!("First VideoShard rx: frame={frame_id}, chunk={chunk_idx}/{num_chunks}, shard={shard_idx}/{data_shards}+{parity_shards}, pt_len={}", pt.len()));
                                    }
                                    if frame_id > last_completed_frame_id && num_chunks > 0 && (chunk_idx as usize) < num_chunks && data_shards > 0 && shard_idx < total_shards {
                                        let entry = chunk_shards.entry((frame_id, chunk_idx)).or_insert_with(|| FrameBuffer {
                                            data_shards,
                                            parity_shards,
                                            shards: vec![None; total_shards],
                                        });
                                        if entry.shards.len() == total_shards {
                                            entry.shards[shard_idx] = Some(pt[9..].to_vec());
                                            if entry.shards.iter().filter(|s| s.is_some()).count() >= entry.data_shards {
                                                let fb = chunk_shards.remove(&(frame_id, chunk_idx)).unwrap();
                                                match FecDecoder::new(fb.data_shards, fb.parity_shards) {
                                                    Ok(fec) => match fec.decode_frame(fb.shards) {
                                                        Ok(chunk_bytes) => {
                                                            let cvec = completed_chunks
                                                                .entry(frame_id)
                                                                .or_insert_with(|| vec![None; num_chunks]);
                                                            if cvec.len() == num_chunks {
                                                                cvec[chunk_idx as usize] = Some(chunk_bytes);
                                                            }
                                                            if cvec.iter().all(|c| c.is_some()) {
                                                                let full_chunks = completed_chunks.remove(&frame_id).unwrap();
                                                                let total_len: usize = full_chunks.iter().map(|c| c.as_ref().map_or(0, |v| v.len())).sum();
                                                                let mut frame_bytes = Vec::with_capacity(total_len);
                                                                for ch in full_chunks.into_iter().flatten() {
                                                                    frame_bytes.extend_from_slice(&ch);
                                                                }
                                                                let prev_frame = last_completed_frame_id;
                                                                last_completed_frame_id = frame_id;
                                                                if prev_frame > 0 && frame_id > prev_frame + 1 {
                                                                    let skipped = (frame_id - prev_frame - 1) as u64;
                                                                    dropped_win += skipped;
                                                                    need_idr_req = true;
                                                                    gap_warn_count += 1;
                                                                    if gap_warn_count <= 5 || gap_warn_count % 20 == 0 {
                                                                        emit_log(jvm, &cb, &format!("WARN: Frame gap (expected={}, got={}, skipped={skipped}) -> requesting IDR", prev_frame + 1, frame_id));
                                                                    }
                                                                }
                                                                frames_win += 1;
                                                                if !first_frame_logged {
                                                                    first_frame_logged = true;
                                                                    let head: String = frame_bytes.iter().take(12).map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
                                                                    emit_log(jvm, &cb, &format!("First video frame decoded: {} bytes, head=[{head}]", frame_bytes.len()));
                                                                }
                                                                if let Ok(mut jenv) = jvm.attach_current_thread() {
                                                                    if let Ok(jarr) = jenv.byte_array_from_slice(&frame_bytes) {
                                                                        let _ = jenv.call_method(
                                                                            &cb,
                                                                            "onVideoFrame",
                                                                            "([B)V",
                                                                            &[JValue::Object(&jarr)],
                                                                        );
                                                                        if jenv.exception_check().unwrap_or(false) {
                                                                            let _ = jenv.exception_clear();
                                                                            emit_log(jvm, &cb, "ERROR: Java exception in onVideoFrame");
                                                                        }
                                                                    }
                                                                }
                                                                chunk_shards.retain(|&(id, _), _| id + 2 > frame_id);
                                                                completed_chunks.retain(|&id, _| id + 2 > frame_id);
                                                            }
                                                        }
                                                        Err(e) => {
                                                            fec_err_win += 1;
                                                            if fec_err_win <= 3 {
                                                                emit_log(jvm, &cb, &format!("WARN: FEC decode_frame failed (frame={frame_id}, chunk={chunk_idx}): {e}"));
                                                            }
                                                        }
                                                    },
                                                    Err(e) => {
                                                        fec_err_win += 1;
                                                        if fec_err_win <= 3 {
                                                            emit_log(jvm, &cb, &format!("WARN: FecDecoder::new failed: {e}"));
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            Err(_) => {
                                decrypt_err_win += 1;
                                if decrypt_err_win <= 3 {
                                    emit_log(jvm, &cb, &format!("WARN: VideoShard decrypt failed (seq={}, len={})", rhdr.sequence, rpayload.len()));
                                }
                            }
                        }
                    }
                }
            }
        }

        if FORCE_IDR_REQ.swap(false, Ordering::SeqCst) {
            need_idr_req = true;
        }
        if (need_idr_req && last_fb.elapsed() >= Duration::from_millis(150))
            || last_fb.elapsed() >= Duration::from_millis(250)
        {
            let total = frames_win + dropped_win;
            let loss_ppm = if need_idr_req {
                if total > 0 {
                    ((dropped_win.max(1) * 1_000_000) / total.max(1)) as u32
                } else {
                    10_000
                }
            } else {
                0
            };
            let fb = FeedbackPacket {
                rtt_us: 15_000,
                jitter_us: 2_000,
                loss_rate_ppm: loss_ppm,
                last_good_frame_id: last_completed_frame_id,
            };
            if let Ok(fb_json) = serde_json::to_vec(&fb) {
                if let Ok(ct) = cipher.encrypt_with_nonce(input_seq as u64, &fb_json) {
                    let fb_pkt = encode_packet(&PacketHeader::new(PacketType::Feedback, session_id, input_seq), &ct);
                    input_seq = input_seq.wrapping_add(1);
                    let _ = sock.send_to(&fb_pkt, host_addr).await;
                }
            }
            need_idr_req = false;
            last_fb = std::time::Instant::now();
        }

        if last_ka.elapsed() >= Duration::from_secs(2) {
            emit_log(
                jvm,
                &cb,
                &format!("RX 2s: pkts={rx_pkts_win}, shards={rx_shards_win}, frames={frames_win}, dropped={dropped_win}, dec_err={decrypt_err_win}, fec_err={fec_err_win}"),
            );
            let ping = encode_packet(&PacketHeader::new(PacketType::Ping, session_id, input_seq), b"KA");
            input_seq = input_seq.wrapping_add(1);
            let _ = sock.send_to(&ping, host_addr).await;

            frames_win = 0;
            dropped_win = 0;
            rx_pkts_win = 0;
            rx_shards_win = 0;
            decrypt_err_win = 0;
            fec_err_win = 0;
            last_ka = std::time::Instant::now();
        }
    }

    let bye = encode_packet(&PacketHeader::new(PacketType::Disconnect, session_id, input_seq), b"BYE");
    for _ in 0..3 {
        let _ = sock.send_to(&bye, host_addr).await;
    }
    Ok(())
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeSendMouseRel<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    dx: jint,
    dy: jint,
) {
    if let Ok(guard) = INPUT_TX.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(InputEvent::MouseMoveRelative { dx, dy });
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeSendMouseAbs<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    x_norm: jfloat,
    y_norm: jfloat,
) {
    if let Ok(guard) = INPUT_TX.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(InputEvent::MouseMoveAbsolute {
                x_norm: (x_norm.clamp(0.0, 1.0) * 65535.0).round() as u16,
                y_norm: (y_norm.clamp(0.0, 1.0) * 65535.0).round() as u16,
            });
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeSendTouch<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    pointer_id: jint,
    x_norm: jfloat,
    y_norm: jfloat,
    phase: jint,
) {
    if let Ok(guard) = INPUT_TX.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(InputEvent::Touch {
                pointer_id: pointer_id.max(0) as u32,
                x_norm: (x_norm.clamp(0.0, 1.0) * 65535.0).round() as u16,
                y_norm: (y_norm.clamp(0.0, 1.0) * 65535.0).round() as u16,
                phase: phase.clamp(0, 3) as u8,
            });
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeSendMouseBtn<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    button: jint,
    pressed: jboolean,
) {
    if let Ok(guard) = INPUT_TX.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(InputEvent::MouseButton {
                button: button as u8,
                pressed: pressed != 0,
            });
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeSendGamepad<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    buttons: jint,
    lt: jint,
    rt: jint,
    lx: jint,
    ly: jint,
    rx: jint,
    ry: jint,
) {
    if let Ok(guard) = INPUT_TX.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(InputEvent::Gamepad(GamepadState {
                player_index: 0,
                kind: ControllerKind::Xbox360,
                buttons: buttons as u32,
                left_trigger: lt.clamp(0, 255) as u16,
                right_trigger: rt.clamp(0, 255) as u16,
                thumb_lx: lx.clamp(-32768, 32767) as i16,
                thumb_ly: ly.clamp(-32768, 32767) as i16,
                thumb_rx: rx.clamp(-32768, 32767) as i16,
                thumb_ry: ry.clamp(-32768, 32767) as i16,
                share_pressed: false,
            }));
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeRequestIdr<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) {
    FORCE_IDR_REQ.store(true, Ordering::SeqCst);
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeStopSession<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) {
    SESSION_ACTIVE.store(false, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_caps_never_requests_444() {
        let json = build_android_caps_json(true, true, true, true, true, 2400, 1080, 120, true);
        let caps: DecoderCapabilities = serde_json::from_str(&json).unwrap();
        assert!(!caps.supports_444);
        assert!(caps.use_vdd);
        assert_eq!(caps.hw_codecs[0], VideoCodec::Av1);
    }
}
