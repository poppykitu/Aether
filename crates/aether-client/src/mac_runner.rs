use crate::config::{build_client_capabilities, ClientConfig};
use crate::mac_settings::{MacLiveSettings, MenuOutcome};
use crate::mac_stream_pump::{copy_recent_log_to_clipboard, pump_stream_mac, sync_ui_settings, PumpCtx, PumpExit};
use crate::mac_ui::{run_main_ui_loop, UiCommand};
use aether_client_core::{
    connect_to_host, perform_client_handshake, ClientHandshakeParams, ConnectParams, StreamSession,
};
use aether_mac_native::{
    client_screen_size, decoder_is_supported, AetherCodec, MacDisplayInfo, MenuAction,
};
use aether_proto::{encode_pin_ready_tag, AetherKeypair, VideoCodec};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use std::time::{Duration, Instant};
use tracing::{error, info, warn};

/// Runs the Aether client on macOS with AppKit/Metal/VideoToolbox strictly on the main thread
/// and the Tokio networking + CoreAudio loop on a dedicated background thread.
pub fn run_client_macos(cfg: ClientConfig) -> anyhow::Result<()> {
    let (ui_tx, ui_rx) = mpsc::sync_channel::<UiCommand>(32);
    let stop_flag = cfg
        .stop_flag
        .clone()
        .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
    let worker_cfg = ClientConfig {
        stop_flag: Some(Arc::clone(&stop_flag)),
        ..cfg
    };

    let worker = std::thread::Builder::new()
        .name("aether-mac-client-net".into())
        .spawn(move || -> anyhow::Result<()> {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()?;
            let res = rt.block_on(worker_loop(worker_cfg, ui_tx.clone()));
            if let Err(ref e) = res {
                error!("macOS client failed: {e:#}");
            }
            let _ = ui_tx.send(UiCommand::Close);
            res
        })?;

    run_main_ui_loop(ui_rx, &stop_flag);
    stop_flag.store(true, Ordering::SeqCst);
    match worker.join() {
        Ok(res) => res,
        Err(_) => anyhow::bail!("aether-mac-client network thread panicked"),
    }
}

async fn worker_loop(mut cfg: ClientConfig, ui_tx: mpsc::SyncSender<UiCommand>) -> anyhow::Result<()> {
    let mut settings = MacLiveSettings::from_config(&cfg);
    let max_attempts = if cfg.auto_reconnect {
        cfg.max_reconnect_attempts.saturating_add(1)
    } else {
        1
    };
    let mut attempt = 1u32;

    loop {
        if cfg
            .stop_flag
            .as_ref()
            .is_some_and(|f| f.load(Ordering::Relaxed))
        {
            return Ok(());
        }
        settings.apply_to_config(&mut cfg);
        info!("Connect attempt {attempt}/{max_attempts} -> {}", cfg.window_title);
        match worker_once(&cfg, &mut settings, &ui_tx).await {
            Ok(PumpExit::Closed) => return Ok(()),
            Ok(PumpExit::Renegotiate) => {
                info!("Renegotiating stream in-place with updated macOS Menu Bar settings...");
                let _ = ui_tx.send(UiCommand::SetTitle(format!(
                    "{} — Đang áp dụng cài đặt mới...",
                    cfg.window_title
                )));
                attempt = 1;
                tokio::time::sleep(Duration::from_millis(1500)).await;
            }
            Ok(PumpExit::Lost) if attempt < max_attempts => {
                let delay = Duration::from_secs((attempt as u64 * 2).min(6));
                warn!("Host stream lost; reconnecting ({}/{}) in {delay:?}...", attempt + 1, max_attempts);
                let _ = ui_tx.send(UiCommand::SetTitle(format!(
                    "{} [Mất kết nối — đang thử lại...]",
                    cfg.window_title
                )));
                attempt += 1;
                tokio::time::sleep(delay).await;
            }
            Ok(PumpExit::Lost) => anyhow::bail!("connection lost after {attempt} attempt(s)"),
            Err(e) if attempt < max_attempts => {
                let delay = Duration::from_secs((attempt as u64 * 2).min(6));
                warn!("Connect attempt {attempt}/{max_attempts} failed: {e:#}; retrying in {delay:?}...");
                let _ = ui_tx.send(UiCommand::SetTitle(format!(
                    "{} [Lỗi kết nối — thử lại sau {}s]",
                    cfg.window_title,
                    delay.as_secs()
                )));
                attempt += 1;
                tokio::time::sleep(delay).await;
            }
            Err(e) => return Err(e),
        }
    }
}

async fn worker_once(
    cfg: &ClientConfig,
    settings: &mut MacLiveSettings,
    ui_tx: &mpsc::SyncSender<UiCommand>,
) -> anyhow::Result<PumpExit> {
    let total_t0 = Instant::now();
    let (input_tx, mut input_rx) = tokio::sync::mpsc::unbounded_channel();
    let (menu_tx, mut menu_rx) = tokio::sync::mpsc::unbounded_channel::<MenuAction>();
    let closed_flag = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    ui_tx.send(UiCommand::Open {
        title: format!("{} — Đang kết nối...", cfg.window_title),
        codec: AetherCodec::H264,
        input_tx,
        menu_tx,
        closed_flag: Arc::clone(&closed_flag),
        ready_tx,
    })?;
    if !ready_rx.recv().unwrap_or(false) {
        anyhow::bail!("failed to create macOS NativeRenderer");
    }
    sync_ui_settings(ui_tx, settings);
    info!("macOS viewport opened in {} ms", total_t0.elapsed().as_millis());

    let client_kp = AetherKeypair::generate()?;
    let session_id: u32 = rand::random();
    let stop_flag = cfg.stop_flag.clone();
    let window_closed = Arc::clone(&closed_flag);
    let is_stopped = move || {
        window_closed.load(Ordering::Relaxed)
            || stop_flag.as_ref().is_some_and(|f| f.load(Ordering::Relaxed))
    };

    let conn_t0 = Instant::now();
    let Some(conn) = connect_to_host(
        ConnectParams {
            target: cfg.target.clone(),
            client_kp: &client_kp,
            session_id,
            recv_buf_bytes: 4 * 1024 * 1024,
            send_buf_bytes: 4 * 1024 * 1024,
            // Match Windows host's 7s adaptive UDP spray window plus RTT margin.
            punch_timeout: Duration::from_secs(8),
        },
        &is_stopped,
        |msg| info!("{msg}"),
    )
    .await?
    else {
        return Ok(handle_pending_menu(&mut menu_rx, settings, ui_tx, is_stopped()));
    };
    info!("Transport connected in {} ms -> {}", conn_t0.elapsed().as_millis(), conn.host_addr);
    let _ = ui_tx.send(UiCommand::SetTitle(format!("{} — Đang bắt tay Noise_XX...", cfg.window_title)));

    let mut caps = build_client_capabilities(
        decoder_is_supported(AetherCodec::Av1),
        decoder_is_supported(AetherCodec::Hevc),
        decoder_is_supported(AetherCodec::H264),
        client_screen_size(),
        cfg,
    );
    // Apply live Menu Bar overrides without modifying shared build_client_capabilities signature.
    caps.max_bitrate_kbps = (settings.bitrate_kbps > 0).then_some(settings.bitrate_kbps);
    caps.encode_scale_pct = (settings.encode_scale_pct > 0).then_some(settings.encode_scale_pct);
    caps.display_index = if settings.use_vdd {
        None
    } else {
        settings.display_index
    };
    info!("macOS client capabilities: {caps:?}");

    let hs_t0 = Instant::now();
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
        return Ok(handle_pending_menu(&mut menu_rx, settings, ui_tx, is_stopped()));
    };
    info!("Noise_XX handshake OK in {} ms; negotiated={negotiated:?}", hs_t0.elapsed().as_millis());

    let (codec, codec_label) = match negotiated.codec {
        VideoCodec::Av1 => (AetherCodec::Av1, "AV1"),
        VideoCodec::Hevc => (AetherCodec::Hevc, "HEVC"),
        VideoCodec::H264 => (AetherCodec::H264, "H.264"),
    };
    let _ = ui_tx.send(UiCommand::SetCodec(codec));
    let displays: Vec<MacDisplayInfo> = negotiated
        .available_displays
        .iter()
        .map(|d| MacDisplayInfo {
            output_index: d.output_index,
            name: d.name.clone(),
            width: d.width,
            height: d.height,
            is_primary: d.is_primary,
        })
        .collect();
    let supports_hot_display_switch = negotiated.supports_hot_display_switch;
    if supports_hot_display_switch {
        info!("Host reported {} physical display(s) (hot-switch supported)", displays.len());
    } else if !displays.is_empty() {
        info!("Host reported {} physical display(s) (legacy Host — will renegotiate to switch)", displays.len());
    }
    let _ = ui_tx.send(UiCommand::SetDisplays(displays));
    sync_ui_settings(ui_tx, settings);
    let _ = ui_tx.send(UiCommand::SetTitle(format!(
        "{} — Chờ khung hình đầu tiên ({codec_label})...",
        cfg.window_title
    )));

    let session = StreamSession::new(conn.sock, conn.host_addr, session_id, cipher);
    let mut ctx = PumpCtx {
        ui_tx,
        base_title: &cfg.window_title,
        codec_label,
        supports_hot_display_switch,
        settings,
        input_rx: &mut input_rx,
        menu_rx: &mut menu_rx,
        closed_flag: &closed_flag,
        stop_flag: cfg.stop_flag.as_deref(),
    };
    Ok(pump_stream_mac(session, &mut ctx).await)
}

fn handle_pending_menu(
    menu_rx: &mut tokio::sync::mpsc::UnboundedReceiver<MenuAction>,
    settings: &mut MacLiveSettings,
    ui_tx: &mpsc::SyncSender<UiCommand>,
    stopped: bool,
) -> PumpExit {
    while let Ok(action) = menu_rx.try_recv() {
        match settings.apply_action(action) {
            MenuOutcome::CopyLog => copy_recent_log_to_clipboard(),
            MenuOutcome::ToggleFullscreen => {
                let _ = ui_tx.send(UiCommand::ToggleFullscreen);
            }
            MenuOutcome::ResizePreset(p) => {
                let _ = ui_tx.send(UiCommand::ResizePreset(p));
            }
            MenuOutcome::Disconnect => return PumpExit::Closed,
            _ => {}
        }
    }
    sync_ui_settings(ui_tx, settings);
    if stopped {
        PumpExit::Closed
    } else {
        PumpExit::Lost
    }
}
