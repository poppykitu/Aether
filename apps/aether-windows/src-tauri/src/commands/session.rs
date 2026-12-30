use crate::state::{ui_client_device_id, AppState, ClientSessionView};
#[cfg(target_os = "windows")]
use aether_client::{run_client, ClientConfig};
#[cfg(target_os = "windows")]
use aether_client_core::ConnectTarget;
use aether_proto::HostCommand;
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn respond_approval(
    app_handle: AppHandle,
    state: State<'_, AppState>,
    request_id: u64,
    allow: bool,
    remember: bool,
) -> Result<(), String> {
    {
        let mut st = state.inner.lock().await;
        let from_dev = st
            .pending_approval
            .as_ref()
            .filter(|p| p.request_id == request_id)
            .map(|p| p.from_device.clone());
        st.send_host_command(HostCommand::Approval {
            request_id,
            allow,
            remember,
        });
        if allow && remember {
            if let Some(dev) = from_dev {
                if !st.trusted_devices.contains(&dev) {
                    st.trusted_devices.push(dev);
                    st.persist();
                }
            }
        }
        if st
            .pending_approval
            .as_ref()
            .is_some_and(|p| p.request_id == request_id)
        {
            st.pending_approval = None;
        }
    }
    state.emit_state(&app_handle).await;
    Ok(())
}

#[tauri::command]
pub async fn disconnect_active_session(
    app_handle: AppHandle,
    state: State<'_, AppState>,
    session_id: u32,
) -> Result<(), String> {
    state.inner.lock().await.send_host_command(HostCommand::Disconnect {
        session_id,
        block: false,
    });
    state.emit_state(&app_handle).await;
    Ok(())
}

#[tauri::command]
pub async fn connect_device(
    app_handle: AppHandle,
    state: State<'_, AppState>,
    target_device_id: String,
    target_device_name: String,
    invite_code: Option<String>,
) -> Result<(), String> {
    let (signal_url, stun_url, auth_token, client_dev_id, dev_name, ss) = {
        let mut st = state.inner.lock().await;
        if !st.signed_in {
            return Err("Cần đăng nhập trước khi kết nối tới máy khác".into());
        }
        let token = st
            .saved_device_token
            .clone()
            .ok_or_else(|| "Không tìm thấy phiên đăng nhập hợp lệ".to_string())?;
        st.stop_client_process();
        (
            st.signal_url.clone(),
            st.stun_url.clone(),
            token,
            ui_client_device_id(&st.device_id),
            st.device_name.clone(),
            st.stream_settings.clone(),
        )
    };

    let handle_thread = app_handle.clone();
    let app_thread = state.inner().clone();
    let on_exit = move |err_msg: Option<String>| {
        tauri::async_runtime::handle().spawn(async move {
            {
                let mut st = app_thread.inner.lock().await;
                st.client_thread = None;
                st.client_stop = None;
                st.client_session = None;
                if let Some(msg) = err_msg {
                    st.last_error = Some(msg.clone());
                    st.log(format!("Lỗi Client: {msg}"));
                } else {
                    st.log("Phiên Client đã đóng");
                }
            }
            app_thread.emit_state(&handle_thread).await;
        });
    };

    #[cfg(not(target_os = "windows"))]
    let (stop_flag, thread_handle) = {
        let log_app = state.inner().clone();
        let log_handle = app_handle.clone();
        let on_log: std::sync::Arc<dyn Fn(String) + Send + Sync> =
            std::sync::Arc::new(move |line: String| {
                let app_c = log_app.clone();
                let handle_c = log_handle.clone();
                tauri::async_runtime::handle().spawn(async move {
                    {
                        let mut st = app_c.inner.lock().await;
                        st.log(line);
                    }
                    app_c.emit_state(&handle_c).await;
                });
            });
        crate::platform::spawn_client_process(
            crate::platform::MacClientLaunch {
                signal_url,
                stun_url,
                auth_token,
                device_id: client_dev_id,
                device_name: format!("{dev_name} (Client)"),
                target_device_id: target_device_id.clone(),
                invite_code,
                max_fps: ss.fps,
                codec_pref: ss.codec,
                resolution: ss.resolution,
                use_vdd: ss.use_vdd,
                max_bitrate_kbps: ss.max_bitrate_kbps,
                render_scale: ss.render_scale,
                show_hud: ss.show_hud,
                audio_muted: !ss.audio_enabled || ss.mute_host_audio,
                output_index: ss.output_index,
                window_title: format!("Aether — {target_device_name}"),
            },
            on_log,
            on_exit,
        )?
    };

    #[cfg(target_os = "windows")]
    let (stop_flag, thread_handle) = {
        use std::sync::{atomic::AtomicBool, Arc};
        let stop_flag = Arc::new(AtomicBool::new(false));
        let client_cfg = ClientConfig {
            target: ConnectTarget::Signaling {
                signal_url,
                stun_addr: stun_url,
                auth_token,
                device_id: client_dev_id,
                device_name: format!("{dev_name} (Client)"),
                target_device_id: target_device_id.clone(),
                invite_code: invite_code.filter(|s| !s.trim().is_empty()),
            },
            max_fps: ss.fps,
            codec_pref: ss.codec,
            resolution: ss.resolution,
            use_vdd: ss.use_vdd,
            lan_pin: None,
            window_title: format!("Aether — {target_device_name}"),
            auto_reconnect: true,
            max_reconnect_attempts: 3,
            stop_flag: Some(Arc::clone(&stop_flag)),
        };
        let handle = std::thread::Builder::new()
            .name("aether-client-inproc".into())
            .spawn(move || {
                let err_msg = match tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt
                        .block_on(run_client(client_cfg))
                        .err()
                        .map(|e| format!("{e:#}")),
                    Err(e) => Some(format!("Không thể khởi tạo runtime cho Client: {e}")),
                };
                on_exit(err_msg);
            })
            .map_err(|e| format!("Không thể khởi chạy Aether Client: {e}"))?;
        (stop_flag, handle)
    };

    {
        let mut st = state.inner.lock().await;
        st.client_stop = Some(stop_flag);
        st.client_thread = Some(thread_handle);
        st.client_session = Some(ClientSessionView {
            target_device_id: target_device_id.clone(),
            target_device_name: target_device_name.clone(),
            status: "connected".into(),
        });
        st.log(format!(
            "Đang kết nối tới {target_device_name} ({target_device_id})"
        ));
    }
    state.emit_state(&app_handle).await;
    Ok(())
}

#[tauri::command]
pub async fn disconnect_client(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.inner.lock().await.stop_client_process();
    state.emit_state(&app_handle).await;
    Ok(())
}
