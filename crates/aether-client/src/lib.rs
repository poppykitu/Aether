use aether_client_core::{
    connect_to_host, perform_client_handshake, AbrFeedbackTracker, ClientEvent,
    ClientHandshakeParams, ConnectParams, ConnectTarget, StreamSession,
};
use aether_proto::{
    encode_pin_ready_tag, AetherKeypair, ControllerKind, DecoderCapabilities, GamepadState,
    InputEvent, OpusAudioDecoder, VideoCodec,
};
use aether_win_native::{
    client_screen_size, decoder_is_supported, gamepad_rumble, AetherClientInputEvent, AetherCodec,
    AudioPlayer, NativeRenderer,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use tracing::{info, warn};

/// Configuration for running an Aether Windows streaming client session.
#[derive(Debug, Clone)]
pub struct ClientConfig {
    pub target: ConnectTarget,
    pub max_fps: u32,
    pub codec_pref: String,
    pub resolution: String,
    pub use_vdd: bool,
    pub lan_pin: Option<String>,
    pub window_title: String,
    pub auto_reconnect: bool,
    pub max_reconnect_attempts: u32,
    pub stop_flag: Option<Arc<AtomicBool>>,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            target: ConnectTarget::LanDiscover {
                timeout: Duration::from_secs(10),
            },
            max_fps: 120,
            codec_pref: "auto".into(),
            resolution: "native".into(),
            use_vdd: true,
            lan_pin: None,
            window_title: "Aether Stream".into(),
            auto_reconnect: true,
            max_reconnect_attempts: 3,
            stop_flag: None,
        }
    }
}

/// Builds `DecoderCapabilities` from hardware support and user stream preferences.
pub fn build_client_capabilities(
    hw_av1: bool,
    hw_hevc: bool,
    hw_h264: bool,
    screen_size: (u32, u32),
    cfg: &ClientConfig,
) -> DecoderCapabilities {
    let pref = cfg.codec_pref.trim().to_ascii_lowercase();
    let mut hw_codecs = Vec::new();
    match pref.as_str() {
        "av1" if hw_av1 => hw_codecs.push(VideoCodec::Av1),
        "hevc" | "h265" if hw_hevc => hw_codecs.push(VideoCodec::Hevc),
        "h264" if hw_h264 => hw_codecs.push(VideoCodec::H264),
        _ => {
            if hw_av1 {
                hw_codecs.push(VideoCodec::Av1);
            }
            if hw_hevc {
                hw_codecs.push(VideoCodec::Hevc);
            }
            if hw_h264 || hw_codecs.is_empty() {
                hw_codecs.push(VideoCodec::H264);
            }
        }
    }
    if hw_codecs.is_empty() {
        hw_codecs.push(VideoCodec::H264);
    }

    let (max_width, max_height) = match cfg.resolution.trim().to_ascii_lowercase().as_str() {
        "1440p" => (2560, 1440),
        "1080p" => (1920, 1080),
        "720p" => (1280, 720),
        _ => (screen_size.0.max(1280), screen_size.1.max(720)),
    };

    DecoderCapabilities {
        hw_codecs,
        supports_10bit: true,
        supports_hdr: false,
        supports_444: true,
        max_width,
        max_height,
        max_fps: cfg.max_fps.clamp(30, 240),
        use_vdd: cfg.use_vdd,
        max_bitrate_kbps: None,
        encode_scale_pct: None,
        privacy_blank_monitors: None,
        target_display_index: None,
    }
}

enum LoopExit {
    UserClosed,
    ConnectionLost,
}

/// Connects to the configured host, performs Noise_XX handshake, opens the native D3D11VA
/// viewport, and pumps video/audio/input until the user closes the window.
/// Automatically retries with backoff on transient disconnects when `cfg.auto_reconnect` is set.
pub async fn run_client(cfg: ClientConfig) -> anyhow::Result<()> {
    let max_attempts = if cfg.auto_reconnect {
        cfg.max_reconnect_attempts.saturating_add(1)
    } else {
        1
    };

    for attempt in 1..=max_attempts {
        if cfg
            .stop_flag
            .as_ref()
            .is_some_and(|f| f.load(Ordering::Relaxed))
        {
            return Ok(());
        }
        match run_client_once(&cfg).await {
            Ok(LoopExit::UserClosed) => return Ok(()),
            Ok(LoopExit::ConnectionLost) => {
                if attempt >= max_attempts {
                    anyhow::bail!("connection lost after {attempt} attempt(s)");
                }
                let delay = Duration::from_secs((attempt as u64 * 2).min(6));
                warn!(
                    "Host stream stalled/lost; reconnecting (attempt {}/{}) in {:?}...",
                    attempt + 1,
                    max_attempts,
                    delay
                );
                tokio::time::sleep(delay).await;
            }
            Err(e) => {
                if attempt >= max_attempts {
                    return Err(e);
                }
                let delay = Duration::from_secs((attempt as u64 * 2).min(6));
                warn!(
                    "Connect attempt {attempt}/{max_attempts} failed ({e}); retrying in {:?}...",
                    delay
                );
                tokio::time::sleep(delay).await;
            }
        }
    }
    Ok(())
}

async fn run_client_once(cfg: &ClientConfig) -> anyhow::Result<LoopExit> {
    let client_kp = AetherKeypair::generate()?;
    let session_id: u32 = rand::random();
    let stop_flag = cfg.stop_flag.clone();
    let is_stopped = move || {
        stop_flag
            .as_ref()
            .is_some_and(|f| f.load(Ordering::Relaxed))
    };
    let Some(conn) = connect_to_host(
        ConnectParams {
            target: cfg.target.clone(),
            client_kp: &client_kp,
            session_id,
            recv_buf_bytes: 4 * 1024 * 1024,
            send_buf_bytes: 4 * 1024 * 1024,
            punch_timeout: Duration::from_secs(6),
        },
        &is_stopped,
        |msg| info!("{msg}"),
    )
    .await?
    else {
        if is_stopped() {
            return Ok(LoopExit::UserClosed);
        }
        anyhow::bail!("connection aborted");
    };

    let caps = build_client_capabilities(
        decoder_is_supported(AetherCodec::Av1),
        decoder_is_supported(AetherCodec::Hevc),
        decoder_is_supported(AetherCodec::H264),
        client_screen_size(),
        cfg,
    );
    info!("Client capabilities: {caps:?}");

    let ready_tag = encode_pin_ready_tag(b"aether-client-ready", cfg.lan_pin.as_deref());
    let Some((cipher, negotiated, _)) = perform_client_handshake(
        &conn.sock,
        ClientHandshakeParams {
            host_addr: conn.host_addr,
            session_id,
            client_kp: &client_kp,
            caps: &caps,
            ready_tag: &ready_tag,
            expected_remote_pubkey: conn.expected_host_pub.as_deref(),
        },
        &is_stopped,
    )
    .await?
    else {
        if is_stopped() {
            return Ok(LoopExit::UserClosed);
        }
        anyhow::bail!("handshake aborted");
    };
    info!("Host negotiated stream: {negotiated:?}");

    let codec = match negotiated.codec {
        VideoCodec::Av1 => AetherCodec::Av1,
        VideoCodec::Hevc => AetherCodec::Hevc,
        VideoCodec::H264 => AetherCodec::H264,
    };
    let renderer = NativeRenderer::new(&cfg.window_title, 1280, 720, codec)
        .ok_or_else(|| anyhow::anyhow!("failed to create NativeRenderer"))?;

    let session = StreamSession::new(conn.sock, conn.host_addr, session_id, cipher);
    Ok(run_stream_loop(session, renderer, cfg.stop_flag.as_deref()).await)
}

fn map_native_input(ev: AetherClientInputEvent) -> Option<InputEvent> {
    match ev.kind {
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
    }
}

async fn run_stream_loop(
    mut session: StreamSession,
    mut renderer: NativeRenderer,
    stop_flag: Option<&AtomicBool>,
) -> LoopExit {
    let mut audio_player: Option<AudioPlayer> = None;
    let mut opus_dec = OpusAudioDecoder::new().ok();
    let mut opus_pcm = vec![0i16; 480 * 2];
    let mut last_audio_seq = 0u32;

    let mut abr_tracker = AbrFeedbackTracker::new();
    let mut last_stat = Instant::now();
    let mut last_rx = Instant::now();
    let mut frames_decoded = 0u64;
    let mut prev_frames = 0u64;
    let mut dropped_frames = 0u64;
    let mut decrypt_errors = 0u64;
    let mut fec_us = 0u128;
    let mut dec_us = 0u128;
    let mut window_frames = 0u64;

    loop {
        if stop_flag.is_some_and(|f| f.load(Ordering::Relaxed)) || !renderer.pump_events() {
            session.send_disconnect().await;
            warn!("Aether client window closed");
            return LoopExit::UserClosed;
        }
        while let Some(ev) = renderer.pop_input() {
            if let Some(pev) = map_native_input(ev) {
                session.send_input(&pev).await;
            }
        }

        for event in session.poll_packets(Duration::from_millis(8)).await {
            match event {
                ClientEvent::VideoFrame(frame) => {
                    last_rx = Instant::now();
                    fec_us += frame.fec_us;
                    let t_dec = Instant::now();
                    renderer.present_frame(&frame.data);
                    dec_us += t_dec.elapsed().as_micros();
                    abr_tracker.on_frame(frame.skipped_frames);
                    dropped_frames += frame.skipped_frames;
                    frames_decoded += 1;
                    window_frames += 1;
                }
                ClientEvent::AudioFrame { sequence, payload } => {
                    last_rx = Instant::now();
                    handle_audio_frame(
                        sequence,
                        &payload,
                        &mut last_audio_seq,
                        &mut audio_player,
                        &mut opus_dec,
                        &mut opus_pcm,
                    );
                }
                ClientEvent::RumbleFeedback {
                    player_index,
                    left_motor,
                    right_motor,
                } => {
                    last_rx = Instant::now();
                    gamepad_rumble(player_index, left_motor, right_motor);
                }
                ClientEvent::Pong { .. } => {}
                ClientEvent::CursorShape { .. } => {}
                ClientEvent::DisplayList { .. } => {}
                ClientEvent::DecryptError { .. } => {
                    decrypt_errors += 1;
                }
            }
        }

        if frames_decoded > 0 && last_rx.elapsed() >= Duration::from_secs(10) {
            warn!("No packets received from host for 10s; marking connection lost");
            return LoopExit::ConnectionLost;
        }

        if last_stat.elapsed() >= Duration::from_secs(2) {
            session.send_keepalive_ping().await;
            let fb = abr_tracker.take_feedback(session.last_completed_frame_id(), 10_000);
            session.send_feedback(&fb).await;

            let secs = last_stat.elapsed().as_secs_f32();
            let fps = (frames_decoded - prev_frames) as f32 / secs;
            let fec_ms = if window_frames > 0 {
                (fec_us as f32 / window_frames as f32) / 1000.0
            } else {
                0.0
            };
            let dec_ms = if window_frames > 0 {
                (dec_us as f32 / window_frames as f32) / 1000.0
            } else {
                0.0
            };
            prev_frames = frames_decoded;
            info!(
                "Client perf: fps={fps:.1}, fec_avg={fec_ms:.2} ms, dec+present_avg={dec_ms:.2} ms, dropped={dropped_frames}, decrypt_err={decrypt_errors}, fec_err={}",
                session.fec_errors()
            );
            last_stat = Instant::now();
            fec_us = 0;
            dec_us = 0;
            window_frames = 0;
        }
    }
}

fn handle_audio_frame(
    sequence: u32,
    pt: &[u8],
    last_audio_seq: &mut u32,
    audio_player: &mut Option<AudioPlayer>,
    opus_dec: &mut Option<OpusAudioDecoder>,
    opus_pcm: &mut [i16],
) {
    if sequence <= *last_audio_seq {
        return;
    }
    let lost = *last_audio_seq > 0 && sequence > *last_audio_seq + 1;
    *last_audio_seq = sequence;
    if pt.len() <= 4 {
        return;
    }
    let sample_rate = u32::from_le_bytes([pt[0], pt[1], pt[2], pt[3]]);
    if audio_player.is_none() {
        *audio_player = AudioPlayer::new(sample_rate, 2);
    }
    if let (Some(ref mut player), Some(ref mut dec)) = (audio_player, opus_dec) {
        if lost {
            if let Ok(plc_frames) = dec.decode(&[], opus_pcm, true) {
                player.write_i16(&opus_pcm[..plc_frames * 2]);
            }
        }
        if let Ok(frames) = dec.decode(&pt[4..], opus_pcm, false) {
            player.write_i16(&opus_pcm[..frames * 2]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_caps_respects_codec_resolution_and_vdd() {
        let cfg = ClientConfig {
            max_fps: 90,
            codec_pref: "hevc".into(),
            resolution: "1080p".into(),
            use_vdd: false,
            ..Default::default()
        };
        let caps = build_client_capabilities(true, true, true, (2560, 1440), &cfg);
        assert_eq!(caps.hw_codecs, vec![VideoCodec::Hevc]);
        assert_eq!((caps.max_width, caps.max_height), (1920, 1080));
        assert_eq!(caps.max_fps, 90);
        assert!(!caps.use_vdd);
    }
}
