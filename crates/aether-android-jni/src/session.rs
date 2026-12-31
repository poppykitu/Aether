use crate::jstr;
use aether_client_core::{
    connect_to_host, perform_client_handshake, ClientEvent, ClientHandshakeParams, ConnectParams,
    ConnectTarget, StreamSession,
};
use aether_proto::{
    AetherKeypair, ControlMessage, DecoderCapabilities, FeedbackPacket, InputEvent, VideoCodec,
};
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tokio::sync::mpsc;

pub(crate) static SESSION_ACTIVE: AtomicBool = AtomicBool::new(false);
static SESSION_GEN: AtomicU64 = AtomicU64::new(0);
pub(crate) static FORCE_IDR_REQ: AtomicBool = AtomicBool::new(false);
pub(crate) static INPUT_TX: Mutex<Option<mpsc::UnboundedSender<InputEvent>>> = Mutex::new(None);
pub(crate) static MIC_TX: Mutex<Option<mpsc::UnboundedSender<Vec<u8>>>> = Mutex::new(None);
pub(crate) static CONTROL_TX: Mutex<Option<mpsc::UnboundedSender<ControlMessage>>> =
    Mutex::new(None);

fn read_leb128(data: &[u8], pos: &mut usize) -> Option<usize> {
    let mut val = 0usize;
    for shift in (0..28).step_by(7) {
        let b = *data.get(*pos)?;
        *pos += 1;
        val |= ((b & 0x7F) as usize) << shift;
        if (b & 0x80) == 0 {
            return Some(val);
        }
    }
    None
}

fn is_annexb_keyframe(data: &[u8], is_hevc: bool) -> bool {
    let mut i = 0usize;
    while i + 3 < data.len() {
        let sc_len = if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            3
        } else if i + 4 < data.len()
            && data[i] == 0
            && data[i + 1] == 0
            && data[i + 2] == 0
            && data[i + 3] == 1
        {
            4
        } else {
            i += 1;
            continue;
        };
        let hdr_idx = i + sc_len;
        if hdr_idx >= data.len() {
            break;
        }
        let b = data[hdr_idx];
        if is_hevc {
            let nal_type = (b >> 1) & 0x3F;
            if matches!(nal_type, 19 | 20 | 21 | 32) {
                return true;
            }
        } else {
            let nal_type = b & 0x1F;
            if matches!(nal_type, 5 | 7) {
                return true;
            }
        }
        i = hdr_idx + 1;
    }
    false
}

fn is_keyframe_payload(codec: VideoCodec, data: &[u8]) -> bool {
    match codec {
        VideoCodec::Av1 => {
            let mut pos = 0usize;
            for _ in 0..6 {
                let Some(&hdr) = data.get(pos) else {
                    break;
                };
                pos += 1;
                let obu_type = (hdr >> 3) & 0x0F;
                if obu_type == 1 {
                    // OBU_SEQUENCE_HEADER
                    return true;
                }
                let has_ext = (hdr & 0x04) != 0;
                let has_size = (hdr & 0x02) != 0;
                if has_ext {
                    pos += 1;
                }
                if !has_size {
                    break;
                }
                let Some(sz) = read_leb128(data, &mut pos) else {
                    break;
                };
                pos = pos.saturating_add(sz);
            }
            false
        }
        VideoCodec::Hevc => is_annexb_keyframe(data, true),
        VideoCodec::H264 => is_annexb_keyframe(data, false),
    }
}

fn is_session_alive(my_gen: u64) -> bool {
    SESSION_ACTIVE.load(Ordering::SeqCst) && SESSION_GEN.load(Ordering::SeqCst) == my_gen
}

fn emit_log(jvm: &jni::JavaVM, cb: &GlobalRef, msg: &str) {
    if let Ok(mut env) = jvm.attach_current_thread() {
        let _ = env.with_local_frame(8, |env| -> jni::errors::Result<()> {
            if let Ok(jmsg) = env.new_string(msg) {
                let _ = env.call_method(
                    cb,
                    "onLog",
                    "(Ljava/lang/String;)V",
                    &[JValue::Object(&jmsg)],
                );
                if env.exception_check().unwrap_or(false) {
                    let _ = env.exception_clear();
                }
            }
            Ok(())
        });
    }
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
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
    let my_gen = SESSION_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    SESSION_ACTIVE.store(true, Ordering::SeqCst);

    let ok = match tokio::runtime::Runtime::new() {
        Ok(rt) => rt.block_on(run_android_session(
            &jvm,
            cb_ref.clone(),
            my_gen,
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

    if SESSION_GEN.load(Ordering::SeqCst) == my_gen {
        if let Ok(mut guard) = INPUT_TX.lock() {
            *guard = None;
        }
        if let Ok(mut guard) = MIC_TX.lock() {
            *guard = None;
        }
        if let Ok(mut guard) = CONTROL_TX.lock() {
            *guard = None;
        }
        SESSION_ACTIVE.store(false, Ordering::SeqCst);
    }
    if ok.is_ok() {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_android_session(
    jvm: &jni::JavaVM,
    cb: GlobalRef,
    my_gen: u64,
    direct_ip: String,
    signal_url: String,
    stun_str: String,
    token: String,
    target_id: String,
    invite: String,
    caps_raw: String,
) -> anyhow::Result<()> {
    let client_kp = AetherKeypair::generate()?;
    let session_id: u32 = rand::random();

    let signaling_target = ConnectTarget::Signaling {
        signal_url: signal_url.clone(),
        stun_addr: stun_str.clone(),
        auth_token: token.clone(),
        device_id: "aether-android-client".into(),
        device_name: "Aether-Android".into(),
        target_device_id: target_id.clone(),
        invite_code: Some(invite.clone()),
    };

    // Fast cached-LAN path: try direct IP:port first (zero STUN/UPnP/DNS/Signaling wait).
    // If unreachable (e.g. DHCP changed IP or phone switched to 4G), fall back seamlessly to Signaling.
    let direct_attempt = if !direct_ip.trim().is_empty() {
        let addr = direct_ip.trim().to_string();
        emit_log(jvm, &cb, &format!("Fast LAN probe -> {addr}"));
        match tokio::time::timeout(
            Duration::from_millis(350),
            connect_to_host(
                ConnectParams {
                    target: ConnectTarget::Direct { addr },
                    client_kp: &client_kp,
                    session_id,
                    recv_buf_bytes: 2 * 1024 * 1024,
                    send_buf_bytes: 1024 * 1024,
                    punch_timeout: Duration::from_millis(300),
                },
                || !is_session_alive(my_gen),
                |msg| emit_log(jvm, &cb, msg),
            ),
        )
        .await
        {
            Ok(Ok(Some(conn))) => {
                // Verify host responds quickly to Noise_XX handshake on the cached LAN address
                let caps_check: DecoderCapabilities = serde_json::from_str(&caps_raw)?;
                match tokio::time::timeout(
                    Duration::from_millis(300),
                    perform_client_handshake(
                        &conn.sock,
                        ClientHandshakeParams {
                            host_addr: conn.host_addr,
                            session_id,
                            client_kp: &client_kp,
                            caps: &caps_check,
                            ready_tag: b"aether-android-ready",
                            expected_remote_pubkey: conn.expected_host_pub.as_deref(),
                        },
                        || !is_session_alive(my_gen),
                    ),
                )
                .await
                {
                    Ok(Ok(Some((cipher, negotiated, _)))) => {
                        Some((conn, caps_check, cipher, negotiated))
                    }
                    _ => {
                        emit_log(
                            jvm,
                            &cb,
                            "Cached LAN IP did not answer handshake; falling back to Signaling...",
                        );
                        None
                    }
                }
            }
            _ => {
                emit_log(
                    jvm,
                    &cb,
                    "Cached LAN IP unreachable; falling back to Signaling...",
                );
                None
            }
        }
    } else {
        None
    };

    let (conn, caps, cipher, negotiated) = if let Some(fast) = direct_attempt {
        fast
    } else {
        let Some(conn) = connect_to_host(
            ConnectParams {
                target: signaling_target,
                client_kp: &client_kp,
                session_id,
                recv_buf_bytes: 2 * 1024 * 1024,
                send_buf_bytes: 1024 * 1024,
                punch_timeout: Duration::from_secs(6),
            },
            || !is_session_alive(my_gen),
            |msg| emit_log(jvm, &cb, msg),
        )
        .await?
        else {
            return Ok(());
        };

        let caps: DecoderCapabilities = serde_json::from_str(&caps_raw)?;
        emit_log(
            jvm,
            &cb,
            &format!(
                "Client caps: codecs={:?}, {}x{}@{}fps, 10bit={}",
                caps.hw_codecs, caps.max_width, caps.max_height, caps.max_fps, caps.supports_10bit
            ),
        );
        let Some((cipher, negotiated, _)) = perform_client_handshake(
            &conn.sock,
            ClientHandshakeParams {
                host_addr: conn.host_addr,
                session_id,
                client_kp: &client_kp,
                caps: &caps,
                ready_tag: b"aether-android-ready",
                expected_remote_pubkey: conn.expected_host_pub.as_deref(),
            },
            || !is_session_alive(my_gen),
        )
        .await?
        else {
            return Ok(());
        };
        (conn, caps, cipher, negotiated)
    };
    emit_log(jvm, &cb, "Noise_XX transport established");

    // Cache LAN IPv4 endpoint on Android whenever connected directly over LAN
    if let std::net::IpAddr::V4(v4) = conn.host_addr.ip() {
        if v4.is_private() {
            let lan_str = conn.host_addr.to_string();
            if let Ok(mut jenv) = jvm.attach_current_thread() {
                if let Ok(jstr) = jenv.new_string(&lan_str) {
                    let _ = jenv.call_method(
                        &cb,
                        "onLanEndpoint",
                        "(Ljava/lang/String;)V",
                        &[JValue::Object(&jstr)],
                    );
                }
                if jenv.exception_check().unwrap_or(false) {
                    let _ = jenv.exception_clear();
                }
            }
        }
    }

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
    emit_log(
        jvm,
        &cb,
        &format!(
            "Negotiated {:?} ({}x{}@{}fps)",
            negotiated.codec, caps.max_width, caps.max_height, caps.max_fps
        ),
    );

    let (tx, mut rx) = mpsc::unbounded_channel::<InputEvent>();
    if let Ok(mut guard) = INPUT_TX.lock() {
        *guard = Some(tx);
    }
    let (mic_tx, mut mic_rx) = mpsc::unbounded_channel::<Vec<u8>>();
    if let Ok(mut guard) = MIC_TX.lock() {
        *guard = Some(mic_tx);
    }
    let (ctrl_tx, mut ctrl_rx) = mpsc::unbounded_channel::<ControlMessage>();
    if let Ok(mut guard) = CONTROL_TX.lock() {
        *guard = Some(ctrl_tx);
    }

    let mut session = StreamSession::new(conn.sock, conn.host_addr, session_id, cipher);
    session.send_keepalive_ping().await;
    let mut last_ka = std::time::Instant::now();
    let mut last_fb = std::time::Instant::now();
    let mut last_metrics = std::time::Instant::now();
    let mut last_host_rx = std::time::Instant::now();
    let mut prev_total_rx = 0u64;
    let mut need_idr_req = false;
    let mut waiting_for_idr = false;
    let mut waiting_idr_since = std::time::Instant::now();
    let negotiated_codec = negotiated.codec;
    let mut gap_warn_count = 0u64;
    let mut frames_win = 0u64;
    let mut dropped_win = 0u64;
    let mut frames_metric_win = 0u64;
    let mut dropped_metric_win = 0u64;
    let mut prev_rx_pkts = 0u64;
    let mut prev_rx_shards = 0u64;
    let mut decrypt_err_win = 0u64;
    let mut first_any_pkt_logged = false;
    let mut first_frame_logged = false;

    emit_log(
        jvm,
        &cb,
        &format!(
            "Entering RX loop (session={session_id}, host={})",
            conn.host_addr
        ),
    );

    while is_session_alive(my_gen) {
        tokio::select! {
            biased;
            Some(ev) = rx.recv() => {
                session.send_input(&ev).await;
                while let Ok(more) = rx.try_recv() {
                    session.send_input(&more).await;
                }
            }
            Some(ctrl_msg) = ctrl_rx.recv() => {
                session.send_control(&ctrl_msg).await;
                while let Ok(more) = ctrl_rx.try_recv() {
                    session.send_control(&more).await;
                }
            }
            Some(mic_pkt) = mic_rx.recv() => {
                session.send_mic_frame(&mic_pkt).await;
                while let Ok(more) = mic_rx.try_recv() {
                    session.send_mic_frame(&more).await;
                }
            }
            _ = session.wait_readable(Duration::from_millis(8)) => {}
        }

        for event in session.try_drain_packets() {
            // Immediately flush any newly queued input events between packet/JNI callbacks
            // so 4G video/audio bursts never delay touch, mouse, or gamepad input.
            while let Ok(ev) = rx.try_recv() {
                session.send_input(&ev).await;
            }
            if !first_any_pkt_logged {
                if let Some(fp) = session.first_packet() {
                    first_any_pkt_logged = true;
                    emit_log(
                        jvm,
                        &cb,
                        &format!(
                            "First UDP rx from {}: type={:?}, session={}, seq={}, len={}",
                            fp.from, fp.packet_type, fp.session_id, fp.sequence, fp.len
                        ),
                    );
                }
            }
            match event {
                ClientEvent::VideoFrame(frame) => {
                    let is_idr = is_keyframe_payload(negotiated_codec, &frame.data);
                    if frame.skipped_frames > 0 {
                        dropped_win += frame.skipped_frames;
                        dropped_metric_win += frame.skipped_frames;
                        // Any missing frame breaks the infinite-GOP DPB reference chain (especially
                        // over 4G); request IDR immediately (Host rate-limits forced IDRs to 1s).
                        need_idr_req = true;
                        gap_warn_count += 1;
                        if gap_warn_count <= 5 || gap_warn_count.is_multiple_of(20) {
                            emit_log(
                                jvm,
                                &cb,
                                &format!(
                                    "WARN: Frame gap (got={}, skipped={})",
                                    frame.frame_id, frame.skipped_frames
                                ),
                            );
                        }
                        if !is_idr {
                            if !waiting_for_idr {
                                waiting_idr_since = std::time::Instant::now();
                            }
                            waiting_for_idr = true;
                            continue;
                        }
                    }
                    if waiting_for_idr {
                        if is_idr {
                            waiting_for_idr = false;
                        } else {
                            // Moonlight-style DPB protection: never feed post-gap P-frames to MediaCodec
                            continue;
                        }
                    }
                    frames_win += 1;
                    frames_metric_win += 1;
                    if !first_frame_logged {
                        first_frame_logged = true;
                        let head: String = frame
                            .data
                            .iter()
                            .take(12)
                            .map(|b| format!("{b:02x}"))
                            .collect::<Vec<_>>()
                            .join(" ");
                        emit_log(
                            jvm,
                            &cb,
                            &format!(
                                "First video frame decoded: {} bytes, head=[{head}]",
                                frame.data.len()
                            ),
                        );
                    }
                    if let Ok(mut jenv) = jvm.attach_current_thread() {
                        let cb_ref = &cb;
                        let mut had_java_ex = false;
                        let _ = jenv.with_local_frame(8, |env| -> jni::errors::Result<()> {
                            if let Ok(jarr) = env.byte_array_from_slice(&frame.data) {
                                let _ = env.call_method(
                                    cb_ref,
                                    "onVideoFrame",
                                    "([B)V",
                                    &[JValue::Object(&jarr)],
                                );
                            }
                            if env.exception_check().unwrap_or(false) {
                                let _ = env.exception_clear();
                                had_java_ex = true;
                            }
                            Ok(())
                        });
                        if had_java_ex {
                            emit_log(jvm, &cb, "ERROR: Java exception in onVideoFrame");
                        }
                    }
                }
                ClientEvent::Pong { .. } => {}
                ClientEvent::DecryptError { sequence, len, .. } => {
                    decrypt_err_win += 1;
                    if decrypt_err_win <= 3 {
                        emit_log(
                            jvm,
                            &cb,
                            &format!("WARN: VideoShard decrypt failed (seq={sequence}, len={len})"),
                        );
                    }
                }
                ClientEvent::RumbleFeedback {
                    left_motor,
                    right_motor,
                    ..
                } => {
                    if let Ok(mut jenv) = jvm.attach_current_thread() {
                        let large = (left_motor >> 8) as i32;
                        let small = (right_motor >> 8) as i32;
                        let _ = jenv.call_method(
                            &cb,
                            "onRumble",
                            "(II)V",
                            &[JValue::Int(large), JValue::Int(small)],
                        );
                        if jenv.exception_check().unwrap_or(false) {
                            let _ = jenv.exception_clear();
                        }
                    }
                }
                ClientEvent::DisplayList {
                    displays,
                    active_index,
                    vdd_attached,
                    monitors_blanked,
                } => {
                    let displays_json = serde_json::to_string(&displays).unwrap_or_else(|_| "[]".into());
                    if let Ok(mut jenv) = jvm.attach_current_thread() {
                        let cb_ref = &cb;
                        let _ = jenv.with_local_frame(8, |env| -> jni::errors::Result<()> {
                            if let Ok(jjson) = env.new_string(&displays_json) {
                                let _ = env.call_method(
                                    cb_ref,
                                    "onDisplayList",
                                    "(Ljava/lang/String;IZZ)V",
                                    &[
                                        JValue::Object(&jjson),
                                        JValue::Int(active_index as i32),
                                        JValue::Bool(if vdd_attached { 1 } else { 0 }),
                                        JValue::Bool(if monitors_blanked { 1 } else { 0 }),
                                    ],
                                );
                            }
                            if env.exception_check().unwrap_or(false) {
                                let _ = env.exception_clear();
                            }
                            Ok(())
                        });
                    }
                }
                ClientEvent::CursorShape {
                    width,
                    height,
                    hotspot_x,
                    hotspot_y,
                    rgba,
                } => {
                    if let Ok(mut jenv) = jvm.attach_current_thread() {
                        let cb_ref = &cb;
                        let _ = jenv.with_local_frame(8, |env| -> jni::errors::Result<()> {
                            if let Ok(jarr) = env.byte_array_from_slice(&rgba) {
                                let _ = env.call_method(
                                    cb_ref,
                                    "onCursorShape",
                                    "(IIII[B)V",
                                    &[
                                        JValue::Int(width as i32),
                                        JValue::Int(height as i32),
                                        JValue::Int(hotspot_x as i32),
                                        JValue::Int(hotspot_y as i32),
                                        JValue::Object(&jarr),
                                    ],
                                );
                            }
                            if env.exception_check().unwrap_or(false) {
                                let _ = env.exception_clear();
                            }
                            Ok(())
                        });
                    }
                }
                ClientEvent::AudioFrame { payload, .. } => {
                    if payload.len() > 4 {
                        let sample_rate =
                            u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]])
                                as i32;
                        let opus_slice = &payload[4..];
                        if let Ok(mut jenv) = jvm.attach_current_thread() {
                            let cb_ref = &cb;
                            let _ = jenv.with_local_frame(8, |env| -> jni::errors::Result<()> {
                                if let Ok(jarr) = env.byte_array_from_slice(opus_slice) {
                                    let _ = env.call_method(
                                        cb_ref,
                                        "onAudioFrame",
                                        "([BI)V",
                                        &[JValue::Object(&jarr), JValue::Int(sample_rate)],
                                    );
                                }
                                if env.exception_check().unwrap_or(false) {
                                    let _ = env.exception_clear();
                                }
                                Ok(())
                            });
                        }
                    }
                }
            }
        }

        if FORCE_IDR_REQ.swap(false, Ordering::SeqCst) {
            need_idr_req = true;
        }
        if waiting_for_idr && waiting_idr_since.elapsed() >= Duration::from_millis(1_100) {
            need_idr_req = true;
            waiting_idr_since = std::time::Instant::now();
        }
        if (need_idr_req && last_fb.elapsed() >= Duration::from_millis(150))
            || last_fb.elapsed() >= Duration::from_millis(250)
        {
            let total = frames_win + dropped_win;
            let loss_ppm = if need_idr_req {
                if total > 0 {
                    (((dropped_win.max(1) * 1_000_000) / total.max(1)) as u32).max(10_000)
                } else {
                    10_000
                }
            } else {
                0
            };
            let fb = FeedbackPacket {
                rtt_us: if session.has_rtt_sample() {
                    session.last_rtt_us()
                } else {
                    15_000
                },
                jitter_us: session.jitter_us(),
                loss_rate_ppm: loss_ppm,
                last_good_frame_id: session.last_completed_frame_id(),
            };
            session.send_feedback(&fb).await;
            need_idr_req = false;
            last_fb = std::time::Instant::now();
        }

        if last_metrics.elapsed() >= Duration::from_millis(500) {
            let elapsed_ms = last_metrics.elapsed().as_millis().max(1) as u64;
            let (udp_loss_pct, bytes_delta) = session.take_metrics_window();
            let frame_tot = frames_metric_win + dropped_metric_win;
            let frame_loss_pct = if frame_tot > 0 {
                (dropped_metric_win as f32 * 100.0) / frame_tot as f32
            } else {
                0.0
            };
            let loss_pct = udp_loss_pct.max(frame_loss_pct).clamp(0.0, 100.0);
            let rtt_ms = if session.has_rtt_sample() {
                session.last_rtt_us() as f32 / 1000.0
            } else {
                -1.0
            };
            let jitter_ms = session.jitter_us() as f32 / 1000.0;
            let bitrate_kbps = ((bytes_delta * 8) / elapsed_ms) as i32;

            if let Ok(mut jenv) = jvm.attach_current_thread() {
                let _ = jenv.call_method(
                    &cb,
                    "onMetrics",
                    "(FFFI)V",
                    &[
                        JValue::Float(rtt_ms),
                        JValue::Float(jitter_ms),
                        JValue::Float(loss_pct),
                        JValue::Int(bitrate_kbps),
                    ],
                );
                if session.has_video_proc_sample() {
                    let video_ms = session.last_video_proc_us() as f32 / 1000.0;
                    let _ =
                        jenv.call_method(&cb, "onVideoLatency", "(F)V", &[JValue::Float(video_ms)]);
                }
                if jenv.exception_check().unwrap_or(false) {
                    let _ = jenv.exception_clear();
                }
            }

            session.send_keepalive_ping().await;
            frames_metric_win = 0;
            dropped_metric_win = 0;
            last_metrics = std::time::Instant::now();
        }

        if last_ka.elapsed() >= Duration::from_secs(2) {
            let rx_pkts_win = session.rx_pkts - prev_rx_pkts;
            let rx_shards_win = session.rx_shards - prev_rx_shards;
            prev_rx_pkts = session.rx_pkts;
            prev_rx_shards = session.rx_shards;
            emit_log(
                jvm,
                &cb,
                &format!(
                    "RX 2s: pkts={rx_pkts_win}, shards={rx_shards_win}, frames={frames_win}, dropped={dropped_win}, dec_err={decrypt_err_win}, fec_err={}",
                    session.fec_errors()
                ),
            );
            session.send_keepalive_ping().await;

            frames_win = 0;
            dropped_win = 0;
            decrypt_err_win = 0;
            last_ka = std::time::Instant::now();
        }

        if session.rx_pkts > prev_total_rx {
            prev_total_rx = session.rx_pkts;
            last_host_rx = std::time::Instant::now();
        } else {
            // Allow extra startup grace while Windows attaches VDD and initializes DXGI capture.
            let rx_timeout = if first_frame_logged {
                Duration::from_secs(3)
            } else {
                Duration::from_secs(12)
            };
            if last_host_rx.elapsed() >= rx_timeout {
                let secs = rx_timeout.as_secs();
                emit_log(
                    jvm,
                    &cb,
                    &format!("Host connection lost ({secs}s RX timeout); triggering reconnect..."),
                );
                return Err(anyhow::anyhow!("host rx timeout ({secs}s)"));
            }
        }
    }

    session.send_disconnect().await;
    Ok(())
}
