#[cfg(target_os = "windows")]
use crate::host_ipc::spawn_host_event_listener;
use crate::state::{AppState, UiStateSnapshot};
use aether_proto::StreamSettings;
use serde::Deserialize;
use tauri::{AppHandle, State};

#[derive(Deserialize)]
pub struct UpdateSettingsPayload {
    pub signal_url: Option<String>,
    pub stun_url: Option<String>,
    pub device_id: Option<String>,
    pub device_name: Option<String>,
    pub stream_settings: Option<StreamSettings>,
    pub direct_lan_enabled: Option<bool>,
    pub reject_when_busy: Option<bool>,
    pub minimize_to_tray: Option<bool>,
    pub auto_start: Option<bool>,
    pub auto_start_admin: Option<bool>,
    pub device_mode: Option<String>,
}

#[tauri::command]
pub async fn update_settings(
    app_handle: AppHandle,
    state: State<'_, AppState>,
    payload: UpdateSettingsPayload,
) -> Result<UiStateSnapshot, String> {
    let snap = {
        let mut st = state.inner.lock().await;
        let mut restart_host = false;
        let mut reload_host_cfg = false;
        if let Some(v) = payload.signal_url.filter(|s| !s.trim().is_empty()) {
            st.signal_url = v.trim().to_string();
        }
        if let Some(v) = payload.stun_url.filter(|s| !s.trim().is_empty()) {
            st.stun_url = v.trim().to_string();
        }
        if let Some(v) = payload.device_id.filter(|s| !s.trim().is_empty()) {
            st.device_id = v.trim().to_string();
        }
        if let Some(v) = payload.device_name.filter(|s| !s.trim().is_empty()) {
            st.device_name = v.trim().to_string();
        }
        if let Some(ss) = payload.stream_settings {
            st.stream_settings = ss;
            reload_host_cfg = true;
        }
        if let Some(lan) = payload.direct_lan_enabled {
            if st.direct_lan_enabled != lan {
                st.direct_lan_enabled = lan;
                reload_host_cfg = true;
            }
        }
        if let Some(busy) = payload.reject_when_busy {
            if st.reject_when_busy != busy {
                st.reject_when_busy = busy;
                reload_host_cfg = true;
            }
        }
        if let Some(tray) = payload.minimize_to_tray {
            st.minimize_to_tray = tray;
        }
        if payload.auto_start.is_some() || payload.auto_start_admin.is_some() {
            let next_admin = payload.auto_start_admin.unwrap_or(st.auto_start_admin);
            let next_auto = if payload.auto_start_admin == Some(true) {
                true
            } else {
                payload.auto_start.unwrap_or(st.auto_start)
            };
            if st.auto_start != next_auto || st.auto_start_admin != next_admin {
                if let Err(e) = crate::autostart::set_auto_start_with_mode(next_auto, next_admin) {
                    st.last_error = Some(e.clone());
                    st.log(e);
                } else {
                    st.auto_start = next_auto;
                    st.auto_start_admin = next_admin;
                }
            }
        }
        if let Some(mode) = payload.device_mode {
            let normalized = match mode.as_str() {
                "host" | "client" | "both" => mode,
                _ => "both".to_string(),
            };
            if st.device_mode != normalized {
                st.device_mode = normalized;
                restart_host = true;
            }
        }
        st.persist();
        if restart_host && st.signed_in {
            if st.device_mode == "client" {
                st.stop_host_process();
            } else if let Some(tok) = st.saved_device_token.clone() {
                st.stop_host_process();
                #[cfg(target_os = "windows")]
                if let Some(ev_rx) = st.ensure_host_process(&tok) {
                    spawn_host_event_listener(ev_rx, state.inner().clone(), app_handle.clone());
                }
                #[cfg(not(target_os = "windows"))]
                let _ = st.ensure_host_process(&tok);
            }
        } else if reload_host_cfg && st.host_running {
            st.sync_host_config();
        }
        st.log("Đã lưu cài đặt Aether");
        st.snapshot()
    };
    state.emit_state(&app_handle).await;
    Ok(snap)
}

#[tauri::command]
pub async fn toggle_host(
    app_handle: AppHandle,
    state: State<'_, AppState>,
    enable: bool,
) -> Result<UiStateSnapshot, String> {
    let snap = {
        let mut st = state.inner.lock().await;
        if !enable {
            st.stop_host_process();
        } else {
            #[cfg(not(target_os = "windows"))]
            return Err(
                "Chế độ Host chưa được hỗ trợ trên macOS. Bạn vẫn có thể kết nối tới Windows Host từ mục Kết nối."
                    .into(),
            );
            #[cfg(target_os = "windows")]
            {
                if st.device_mode == "client" {
                    return Err(
                        "Máy đang ở chế độ Chỉ Client. Hãy đổi sang Cả hai hoặc Chỉ Host trong Cài đặt."
                            .into(),
                    );
                }
                let Some(tok) = st.saved_device_token.clone() else {
                    return Err("Cần đăng nhập trước khi bật Host.".into());
                };
                if let Some(ev_rx) = st.ensure_host_process(&tok) {
                    spawn_host_event_listener(ev_rx, state.inner().clone(), app_handle.clone());
                }
            }
        }
        st.snapshot()
    };
    state.emit_state(&app_handle).await;
    Ok(snap)
}

#[tauri::command]
pub async fn regenerate_lan_pin(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let pin = {
        let n: u32 = 100_000 + (rand::random::<u32>() % 900_000);
        let pin = format!("{n:06}");
        let mut st = state.inner.lock().await;
        st.host_lan_pin = Some(pin.clone());
        st.log("Đã tạo mã PIN LAN 6 số mới");
        if st.host_running {
            st.sync_host_config();
        }
        pin
    };
    state.emit_state(&app_handle).await;
    Ok(pin)
}
