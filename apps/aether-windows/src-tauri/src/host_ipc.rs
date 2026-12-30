use crate::state::{ActiveSessionView, AppState, PendingApprovalView, SessionStatsView};
#[cfg(target_os = "windows")]
use aether_proto::HOST_PIPE_NAME;
use aether_proto::{ClientPermissions, HostCommand, HostEvent};
#[cfg(target_os = "windows")]
use std::time::Duration;
use tauri::AppHandle;
#[cfg(target_os = "windows")]
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
#[cfg(target_os = "windows")]
use tokio::net::windows::named_pipe::ClientOptions;
use tokio::sync::mpsc;

/// Connects to the `SYSTEM` `AetherService` Named Pipe (`\\.\pipe\AetherHostIpc`) and bridges
/// `HostCommand` / `HostEvent` streams.
#[cfg(target_os = "windows")]
pub fn spawn_service_pipe_client(
    ev_tx: mpsc::UnboundedSender<HostEvent>,
    mut cmd_rx: mpsc::UnboundedReceiver<HostCommand>,
) {
    tokio::spawn(async move {
        let mut client = None;
        for _ in 0..25 {
            match ClientOptions::new().open(HOST_PIPE_NAME) {
                Ok(c) => {
                    client = Some(c);
                    break;
                }
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(120)).await;
                }
            }
        }
        let Some(pipe) = client else {
            let _ = ev_tx.send(HostEvent::Error {
                message: "Không thể kết nối tới AetherService Named Pipe.".into(),
            });
            return;
        };

        let (read_half, mut write_half) = tokio::io::split(pipe);
        let mut reader = BufReader::new(read_half).lines();
        loop {
            tokio::select! {
                res = reader.next_line() => {
                    match res {
                        Ok(Some(line)) => {
                            let trimmed = line.trim();
                            if !trimmed.is_empty() {
                                if let Ok(ev) = serde_json::from_str::<HostEvent>(trimmed) {
                                    let _ = ev_tx.send(ev);
                                }
                            }
                        }
                        _ => break,
                    }
                }
                cmd = cmd_rx.recv() => {
                    match cmd {
                        Some(c) => {
                            if let Ok(line) = serde_json::to_string(&c) {
                                if write_half.write_all(format!("{line}\n").as_bytes()).await.is_err() {
                                    break;
                                }
                            }
                        }
                        None => break,
                    }
                }
            }
        }
    });
}

#[cfg(not(target_os = "windows"))]
pub fn spawn_service_pipe_client(
    ev_tx: mpsc::UnboundedSender<HostEvent>,
    _cmd_rx: mpsc::UnboundedReceiver<HostCommand>,
) {
    let _ = ev_tx.send(HostEvent::Error {
        message: "AetherService Named Pipe chỉ khả dụng trên Windows.".into(),
    });
}

fn format_permissions(perms: ClientPermissions) -> String {
    let mut parts = vec!["Xem màn hình"];
    if perms.contains(ClientPermissions::MOUSE_INPUT)
        || perms.contains(ClientPermissions::KEYBOARD_INPUT)
    {
        parts.push("Chuột & Phím");
    }
    if perms.contains(ClientPermissions::GAMEPAD_INPUT) {
        parts.push("Tay cầm");
    }
    if perms.contains(ClientPermissions::MIC_PASSTHRU) {
        parts.push("Micro");
    }
    if perms.contains(ClientPermissions::CLIPBOARD) {
        parts.push("Clipboard");
    }
    parts.join(" · ")
}

/// Consumes in-process [`HostEvent`] messages from `aether_host::run_host` and updates UI state.
pub fn spawn_host_event_listener(
    mut rx: mpsc::UnboundedReceiver<HostEvent>,
    app: AppState,
    handle: AppHandle,
) {
    tokio::spawn(async move {
        while let Some(ev) = rx.recv().await {
            {
                let mut st = app.inner.lock().await;
                match ev {
                    HostEvent::Ready { device_id, lan_pin } => {
                        st.host_running = true;
                        st.host_lan_pin = lan_pin;
                        st.log(format!("Aether Host sẵn sàng ({device_id})"));
                    }
                    HostEvent::ApprovalRequest {
                        request_id,
                        from_device,
                        from_user,
                        perms,
                    } => {
                        st.log(format!(
                            "Yêu cầu kết nối từ {from_device} ({from_user}) — chờ duyệt"
                        ));
                        st.pending_approval = Some(PendingApprovalView {
                            request_id,
                            from_device,
                            from_user,
                            perms_label: format_permissions(perms),
                        });
                    }
                    HostEvent::SessionStarted {
                        session_id,
                        peer,
                        route,
                        codec,
                    } => {
                        st.log(format!("Bắt đầu phiên #{session_id} từ {peer} ({codec:?})"));
                        st.active_session = Some(ActiveSessionView {
                            session_id,
                            peer,
                            route: format!("{route:?}"),
                            codec: format!("{codec:?}"),
                        });
                    }
                    HostEvent::SessionStats {
                        session_id,
                        fps,
                        bitrate_kbps,
                        rtt_ms,
                        loss_ppm,
                    } => {
                        st.session_stats = Some(SessionStatsView {
                            session_id,
                            fps,
                            bitrate_kbps,
                            rtt_ms,
                            loss_ppm,
                        });
                    }
                    HostEvent::SessionEnded { session_id, reason } => {
                        st.log(format!("Kết thúc phiên #{session_id} ({reason:?})"));
                        if st
                            .active_session
                            .as_ref()
                            .is_some_and(|s| s.session_id == session_id)
                        {
                            st.active_session = None;
                            st.session_stats = None;
                        }
                    }
                    HostEvent::Error { message } => {
                        st.log(format!("Lỗi Host: {message}"));
                    }
                }
            }
            app.emit_state(&handle).await;
        }

        {
            let mut st = app.inner.lock().await;
            st.host_running = false;
            st.host_lan_pin = None;
            st.active_session = None;
            st.session_stats = None;
            st.pending_approval = None;
            st.host_cmd_tx = None;
            st.host_thread = None;
        }
        app.emit_state(&handle).await;
    });
}
