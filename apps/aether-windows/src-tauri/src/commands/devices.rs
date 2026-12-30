use crate::state::{ui_control_device_id, AppState, DisplayInfo};
use aether_nat::signaling_client::SignalMsg;
use aether_proto::ClientPermissions;
use serde::Deserialize;
use tauri::{AppHandle, State};

pub fn build_invite_permissions(
    view: bool,
    mouse_kb: bool,
    gamepad: bool,
    mic: bool,
    clipboard: bool,
) -> ClientPermissions {
    let mut perms = ClientPermissions::empty();
    if view {
        perms |= ClientPermissions::VIEW_STREAM;
    }
    if mouse_kb {
        perms |= ClientPermissions::MOUSE_INPUT | ClientPermissions::KEYBOARD_INPUT;
    }
    if gamepad {
        perms |= ClientPermissions::GAMEPAD_INPUT;
    }
    if mic {
        perms |= ClientPermissions::MIC_PASSTHRU;
    }
    if clipboard {
        perms |= ClientPermissions::CLIPBOARD;
    }
    perms
}

#[tauri::command]
pub async fn refresh_devices(state: State<'_, AppState>) -> Result<(), String> {
    let st = state.inner.lock().await;
    let Some(ref tx) = st.signal_tx else {
        return Err("Chưa đăng nhập Signaling".to_string());
    };
    let _ = tx.send(SignalMsg::ListDevices);
    Ok(())
}

#[tauri::command]
pub async fn create_pair_qr(state: State<'_, AppState>) -> Result<(), String> {
    let st = state.inner.lock().await;
    let Some(ref tx) = st.signal_tx else {
        return Err("Chưa đăng nhập Signaling".to_string());
    };
    let _ = tx.send(SignalMsg::CreatePairQr {
        host_device_id: ui_control_device_id(&st.device_id),
    });
    Ok(())
}

#[tauri::command]
pub async fn clear_pair_qr(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.inner.lock().await.pair_qr = None;
    state.emit_state(&app_handle).await;
    Ok(())
}

#[derive(Deserialize)]
pub struct CreateInvitePayload {
    pub mouse_kb: bool,
    pub gamepad: bool,
    pub mic: bool,
    pub clipboard: bool,
}

#[tauri::command]
pub async fn create_invite(
    state: State<'_, AppState>,
    payload: CreateInvitePayload,
) -> Result<(), String> {
    let st = state.inner.lock().await;
    let Some(ref tx) = st.signal_tx else {
        return Err("Chưa đăng nhập Signaling".to_string());
    };
    let perms = build_invite_permissions(
        true,
        payload.mouse_kb,
        payload.gamepad,
        payload.mic,
        payload.clipboard,
    );
    let _ = tx.send(SignalMsg::CreateInvite {
        host_device_id: st.device_id.clone(),
        permissions: perms,
    });
    Ok(())
}

#[tauri::command]
pub async fn list_invites(state: State<'_, AppState>) -> Result<(), String> {
    let st = state.inner.lock().await;
    let tx = st
        .signal_tx
        .as_ref()
        .ok_or_else(|| "Chưa đăng nhập Signaling".to_string())?;
    let _ = tx.send(SignalMsg::ListInvites);
    Ok(())
}

#[tauri::command]
pub async fn revoke_invite(state: State<'_, AppState>, invite_code: String) -> Result<(), String> {
    let mut st = state.inner.lock().await;
    let tx = st
        .signal_tx
        .as_ref()
        .ok_or_else(|| "Chưa đăng nhập Signaling".to_string())?;
    let _ = tx.send(SignalMsg::RevokeInvite {
        invite_code: invite_code.clone(),
    });
    if st.last_invite_code.as_deref() == Some(invite_code.as_str()) {
        st.last_invite_code = None;
    }
    st.log(format!("Đã thu hồi mã mời: {invite_code}"));
    Ok(())
}

#[tauri::command]
pub async fn remove_trusted_device(
    app_handle: AppHandle,
    state: State<'_, AppState>,
    device_id: String,
) -> Result<(), String> {
    {
        let mut st = state.inner.lock().await;
        st.trusted_devices.retain(|d| d != &device_id);
        st.persist();
        if st.host_running {
            st.sync_host_config();
        }
        st.log(format!("Đã xóa thiết bị tin cậy: {device_id}"));
    }
    state.emit_state(&app_handle).await;
    Ok(())
}

#[tauri::command]
pub async fn list_displays(app_handle: AppHandle) -> Result<Vec<DisplayInfo>, String> {
    let primary_name = app_handle
        .primary_monitor()
        .ok()
        .flatten()
        .and_then(|m| m.name().cloned());
    let monitors = app_handle
        .available_monitors()
        .map_err(|e| format!("Không thể đọc danh sách màn hình: {e}"))?;
    let mut out = Vec::with_capacity(monitors.len());
    for (idx, m) in monitors.into_iter().enumerate() {
        let name = m
            .name()
            .cloned()
            .unwrap_or_else(|| format!("Màn hình {}", idx + 1));
        let size = m.size();
        let is_primary = primary_name.as_deref() == Some(name.as_str()) || idx == 0;
        out.push(DisplayInfo {
            index: idx as u32,
            name,
            width: size.width,
            height: size.height,
            is_primary,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::ui_client_device_id;

    #[test]
    fn client_device_id_never_collides_with_host_or_ui() {
        let host = "win-lumi";
        assert_ne!(ui_client_device_id(host), host);
        assert_ne!(ui_client_device_id(host), ui_control_device_id(host));
        assert_eq!(ui_client_device_id(host), "win-lumi-client");
    }

    #[test]
    fn invite_permissions_mapping() {
        let p = build_invite_permissions(true, true, false, true, false);
        assert!(p.contains(ClientPermissions::VIEW_STREAM));
        assert!(p.contains(ClientPermissions::MOUSE_INPUT));
        assert!(p.contains(ClientPermissions::KEYBOARD_INPUT));
        assert!(!p.contains(ClientPermissions::GAMEPAD_INPUT));
        assert!(p.contains(ClientPermissions::MIC_PASSTHRU));
        assert!(!p.contains(ClientPermissions::CLIPBOARD));
    }
}
