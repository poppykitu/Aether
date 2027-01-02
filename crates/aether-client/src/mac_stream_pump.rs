use crate::mac_settings::{MacLiveSettings, MenuOutcome};
use crate::mac_shortcuts::{idr_request_feedback, windows_key_combo};
use crate::mac_ui::UiCommand;
use crate::media::handle_audio_frame;
use aether_client_core::{AbrFeedbackTracker, ClientEvent, StreamSession};
use aether_mac_native::{clipboard_set_text, gamepad_rumble, AudioPlayer, MenuAction};
use aether_proto::{InputEvent, OpusAudioDecoder};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};
use tracing::{info, warn};

/// Result of pumping a single active macOS streaming session.
pub(crate) enum PumpExit {
    Closed,
    Lost,
    Renegotiate,
}

pub(crate) struct PumpCtx<'a> {
    pub ui_tx: &'a mpsc::SyncSender<UiCommand>,
    pub base_title: &'a str,
    pub codec_label: &'a str,
    pub supports_hot_display_switch: bool,
    pub settings: &'a mut MacLiveSettings,
    pub input_rx: &'a mut tokio::sync::mpsc::UnboundedReceiver<InputEvent>,
    pub menu_rx: &'a mut tokio::sync::mpsc::UnboundedReceiver<MenuAction>,
    pub closed_flag: &'a AtomicBool,
    pub stop_flag: Option<&'a AtomicBool>,
}

pub(crate) async fn pump_stream_mac(mut session: StreamSession, ctx: &mut PumpCtx<'_>) -> PumpExit {
    let mut audio_player: Option<AudioPlayer> = None;
    let mut opus_dec = OpusAudioDecoder::new().ok();
    let mut opus_pcm = vec![0i16; 480 * 2];
    let mut last_audio_seq = 0u32;
    let mut abr_tracker = AbrFeedbackTracker::new();
    let mut last_stat = Instant::now();
    let mut last_rx = Instant::now();
    let mut frames_decoded = 0u64;
    let mut prev_frames = 0u64;
    let mut first_frame_logged = false;
    let mut cached_fps = 0.0f32;
    let mut cached_kbps = 0u32;
    let mut cached_loss = 0.0f32;

    sync_ui_settings(ctx.ui_tx, ctx.settings);

    loop {
        if ctx.closed_flag.load(Ordering::Relaxed)
            || ctx.stop_flag.is_some_and(|f| f.load(Ordering::Relaxed))
        {
            info!("Client window closed; sending Disconnect");
            session.send_disconnect().await;
            return PumpExit::Closed;
        }
        while let Ok(action) = ctx.menu_rx.try_recv() {
            if let Some(exit) = handle_menu_action(action, &mut session, ctx, cached_fps, cached_kbps, cached_loss).await {
                return exit;
            }
        }
        while let Ok(pev) = ctx.input_rx.try_recv() {
            session.send_input(&pev).await;
        }
        for event in session.poll_packets(Duration::from_millis(8)).await {
            match event {
                ClientEvent::VideoFrame(frame) => {
                    last_rx = Instant::now();
                    if !first_frame_logged {
                        first_frame_logged = true;
                        info!("First video frame received ({} bytes) — rendering active!", frame.data.len());
                        let _ = ctx.ui_tx.send(UiCommand::SetTitle(format!(
                            "{} [F8: Mouse Lock | F11: Fullscreen | Ctrl+Opt+Shift+Q: Exit]",
                            ctx.base_title
                        )));
                    }
                    if ctx.ui_tx.send(UiCommand::Present(frame.data)).is_err() {
                        session.send_disconnect().await;
                        return PumpExit::Closed;
                    }
                    abr_tracker.on_frame(frame.skipped_frames);
                    frames_decoded += 1;
                }
                ClientEvent::AudioFrame { sequence, payload } => {
                    last_rx = Instant::now();
                    if !ctx.settings.audio_muted {
                        handle_audio_frame(
                            sequence,
                            &payload,
                            &mut last_audio_seq,
                            &mut audio_player,
                            &mut opus_dec,
                            &mut opus_pcm,
                        );
                    }
                }
                ClientEvent::RumbleFeedback { player_index, left_motor, right_motor } => {
                    last_rx = Instant::now();
                    gamepad_rumble(player_index, left_motor, right_motor);
                }
                ClientEvent::DecryptError { packet_type, sequence, len } => {
                    warn!("DecryptError packet={packet_type:?} seq={sequence} len={len}");
                }
                ClientEvent::Pong { .. } | ClientEvent::CursorShape { .. } => {}
            }
        }
        if frames_decoded > 0 && last_rx.elapsed() >= Duration::from_secs(10) {
            warn!("No packets received from host for 10s; marking connection lost");
            return PumpExit::Lost;
        }
        if last_stat.elapsed() >= Duration::from_secs(1) {
            let elapsed = last_stat.elapsed().as_secs_f32().max(0.1);
            session.send_keepalive_ping().await;
            let fb = abr_tracker.take_feedback(session.last_completed_frame_id(), 10_000);
            session.send_feedback(&fb).await;
            let (loss_pct, rx_bytes) = session.take_metrics_window();
            cached_fps = (frames_decoded - prev_frames) as f32 / elapsed;
            cached_kbps = ((rx_bytes as f64 * 8.0) / (elapsed as f64 * 1000.0)) as u32;
            cached_loss = loss_pct;
            prev_frames = frames_decoded;
            push_hud(ctx, &session, cached_fps, cached_kbps, cached_loss);
            info!(
                "macOS client perf: fps={cached_fps:.1}, bitrate={cached_kbps}kbps, loss={cached_loss:.1}%, total_frames={frames_decoded}, fec_err={}",
                session.fec_errors()
            );
            last_stat = Instant::now();
        }
    }
}

pub(crate) async fn handle_menu_action(
    action: MenuAction,
    session: &mut StreamSession,
    ctx: &mut PumpCtx<'_>,
    fps: f32,
    kbps: u32,
    loss: f32,
) -> Option<PumpExit> {
    let outcome = ctx.settings.apply_action(action);
    sync_ui_settings(ctx.ui_tx, ctx.settings);
    push_hud(ctx, session, fps, kbps, loss);
    match outcome {
        MenuOutcome::None => None,
        MenuOutcome::Renegotiate => {
            info!("Menu Bar requested stream renegotiation");
            session.send_disconnect().await;
            tokio::time::sleep(Duration::from_millis(80)).await;
            session.send_disconnect().await;
            Some(PumpExit::Renegotiate)
        }
        MenuOutcome::SwitchDisplay(target) => {
            if ctx.supports_hot_display_switch {
                info!("Hot-switching Host display -> {target} (keeping session warm)");
                session.send_display_switch(target).await;
                None
            } else {
                info!("Host lacks hot display switch support; falling back to renegotiation for display {target}");
                session.send_disconnect().await;
                tokio::time::sleep(Duration::from_millis(80)).await;
                session.send_disconnect().await;
                Some(PumpExit::Renegotiate)
            }
        }
        MenuOutcome::RequestIdr => {
            let fb = idr_request_feedback(
                session.last_completed_frame_id(),
                session.last_rtt_us(),
                session.jitter_us(),
            );
            session.send_feedback(&fb).await;
            info!("Sent IDR keyframe request");
            None
        }
        MenuOutcome::SendKeyCombo(id) => {
            for ev in windows_key_combo(id) {
                session.send_input(&ev).await;
            }
            info!("Sent Windows key combo #{id}");
            None
        }
        MenuOutcome::SyncClipboard => {
            warn!("Clipboard sync unavailable until Host separates ControlReliable nonce");
            None
        }
        MenuOutcome::CopyLog => {
            copy_recent_log_to_clipboard();
            None
        }
        MenuOutcome::ToggleFullscreen => {
            let _ = ctx.ui_tx.send(UiCommand::ToggleFullscreen);
            None
        }
        MenuOutcome::ResizePreset(preset) => {
            let _ = ctx.ui_tx.send(UiCommand::ResizePreset(preset));
            None
        }
        MenuOutcome::Disconnect => {
            info!("Menu Bar requested disconnect");
            session.send_disconnect().await;
            Some(PumpExit::Closed)
        }
    }
}

pub(crate) fn sync_ui_settings(ui_tx: &mpsc::SyncSender<UiCommand>, st: &MacLiveSettings) {
    let _ = ui_tx.send(UiCommand::SetMenuState(st.to_menu_state()));
    let _ = ui_tx.send(UiCommand::SetMouseSens(st.mouse_sens_pct as f32 / 100.0));
    let _ = ui_tx.send(UiCommand::SetMouseLock(st.mouse_locked));
    let _ = ui_tx.send(UiCommand::SetKeepAspect(st.keep_aspect));
}

fn push_hud(
    ctx: &PumpCtx<'_>,
    session: &StreamSession,
    fps: f32,
    kbps: u32,
    loss_pct: f32,
) {
    let rtt_ms = if session.has_rtt_sample() {
        session.last_rtt_us() as f32 / 1000.0
    } else {
        -1.0
    };
    let jitter_ms = if session.has_rtt_sample() {
        session.jitter_us() as f32 / 1000.0
    } else {
        -1.0
    };
    let hud = ctx.settings.build_hud(ctx.codec_label, fps, kbps, rtt_ms, jitter_ms, loss_pct);
    let _ = ctx.ui_tx.send(UiCommand::UpdateHud(hud));
}

pub(crate) fn copy_recent_log_to_clipboard() {
    let home = std::env::var("HOME").unwrap_or_default();
    let path = format!("{home}/Library/Logs/Aether/aether.log");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| format!("Log path: {path}"));
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(150);
    let snippet = lines[start..].join("\n");
    let ok = clipboard_set_text(&snippet);
    info!("Copied {} log lines to clipboard (ok={ok})", lines.len() - start);
}

#[cfg(test)]
#[path = "mac_stream_pump_tests.rs"]
mod tests;
