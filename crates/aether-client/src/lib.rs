pub mod config;
#[cfg(target_os = "macos")]
mod mac_menu_prefs;
#[cfg(target_os = "macos")]
pub mod mac_runner;
#[cfg(target_os = "macos")]
mod mac_settings;
#[cfg(target_os = "macos")]
mod mac_shortcuts;
#[cfg(target_os = "macos")]
mod mac_stream_pump;
#[cfg(target_os = "macos")]
mod mac_ui;
mod media;

pub use config::{build_client_capabilities, ClientConfig};

use crate::media::{handle_audio_frame, map_native_input};
use aether_client_core::{
    connect_to_host, perform_client_handshake, AbrFeedbackTracker, ClientEvent,
    ClientHandshakeParams, ConnectParams, StreamSession,
};
#[cfg(target_os = "macos")]
use aether_mac_native::{
    client_screen_size, decoder_is_supported, gamepad_rumble, AetherCodec, AudioPlayer,
    NativeRenderer,
};
#[cfg(target_os = "windows")]
use aether_win_native::{
    client_screen_size, decoder_is_supported, gamepad_rumble, AetherCodec, AudioPlayer,
    NativeRenderer,
};
use aether_proto::{encode_pin_ready_tag, AetherKeypair, OpusAudioDecoder, VideoCodec};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tracing::{info, warn};

enum LoopExit {
    UserClosed,
    ConnectionLost,
}

/// Connects to the configured host, performs Noise_XX handshake, opens the native
/// viewport, and pumps video/audio/input until the user closes the window.
/// On macOS, prefer [`mac_runner::run_client_macos`] so AppKit runs on the main thread.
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
            Ok(LoopExit::ConnectionLost) if attempt < max_attempts => {
                let delay = Duration::from_secs((attempt as u64 * 2).min(6));
                warn!(
                    "Host stream stalled/lost; reconnecting (attempt {}/{}) in {delay:?}...",
                    attempt + 1,
                    max_attempts
                );
                tokio::time::sleep(delay).await;
            }
            Ok(LoopExit::ConnectionLost) => {
                anyhow::bail!("connection lost after {attempt} attempt(s)");
            }
            Err(e) if attempt < max_attempts => {
                let delay = Duration::from_secs((attempt as u64 * 2).min(6));
                warn!("Connect attempt {attempt}/{max_attempts} failed ({e}); retrying in {delay:?}...");
                tokio::time::sleep(delay).await;
            }
            Err(e) => return Err(e),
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
                ClientEvent::Pong { .. } | ClientEvent::CursorShape { .. } => {}
                ClientEvent::DecryptError { .. } => decrypt_errors += 1,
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
