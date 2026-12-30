use crate::commands::signal_io::connect_and_spawn_reader;
use crate::oauth::{
    build_google_pkce_auth_url, fetch_google_client_id, spawn_oauth_callback_server,
};
use crate::platform;
use crate::state::{AppState, PendingOAuth, UiStateSnapshot};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

#[tauri::command]
pub async fn get_state(state: State<'_, AppState>) -> Result<UiStateSnapshot, String> {
    Ok(state.inner.lock().await.snapshot())
}

#[tauri::command]
pub async fn restore_session(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let (token, signal_url, device_id, device_name, email, auto_heal_svc) = {
        let st = state.inner.lock().await;
        if st.signed_in {
            return Ok(true);
        }
        let Some(ref tok) = st.saved_device_token else {
            return Ok(false);
        };
        let auto_heal = st.onboarding_system_prompted
            && platform::is_service_installed()
            && !platform::is_service_running();
        (
            tok.clone(),
            st.signal_url.clone(),
            st.device_id.clone(),
            st.device_name.clone(),
            st.user_email.clone(),
            auto_heal,
        )
    };

    if auto_heal_svc {
        let _ = platform::restart_service();
        for _ in 0..15 {
            if platform::is_service_running() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        }
    }

    match connect_and_spawn_reader(
        &state,
        &app_handle,
        &signal_url,
        &token,
        &device_id,
        &device_name,
        "qr-saved",
        email,
        Some(token.clone()),
    )
    .await
    {
        Ok(()) => Ok(true),
        Err(e) => {
            let mut st = state.inner.lock().await;
            st.log(format!("Không thể tự khôi phục phiên đã lưu: {e}"));
            Ok(false)
        }
    }
}

#[tauri::command]
pub async fn cancel_login_qr(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    {
        let mut st = state.inner.lock().await;
        if let Some(cancel) = st.login_ws_cancel.take() {
            let _ = cancel.send(());
        }
        st.login_qr = None;
        st.login_qr_loading = false;
    }
    state.emit_state(&app_handle).await;
    Ok(())
}

#[tauri::command]
pub async fn start_google_login(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let (signal_url, device_id, device_name) = {
        let st = state.inner.lock().await;
        (
            st.signal_url.clone(),
            st.device_id.clone(),
            st.device_name.clone(),
        )
    };

    let client_id = fetch_google_client_id(&state.http, &signal_url).await?;
    {
        let mut st = state.inner.lock().await;
        if let Some(tx) = st.oauth_shutdown.take() {
            let _ = tx.send(());
        }
    }

    let (redirect_uri, shutdown_tx) =
        spawn_oauth_callback_server(state.inner().clone(), app_handle.clone()).await?;
    let state_bytes: [u8; 16] = rand::random();
    let oauth_state = URL_SAFE_NO_PAD.encode(state_bytes);
    let pkce = build_google_pkce_auth_url(&client_id, &redirect_uri, &oauth_state);

    {
        let mut st = state.inner.lock().await;
        st.oauth_pending = true;
        st.last_error = None;
        st.oauth_shutdown = Some(shutdown_tx);
        st.pending_oauth = Some(PendingOAuth {
            state: oauth_state,
            code_verifier: pkce.code_verifier,
            redirect_uri,
            signal_url,
            device_id,
            device_name,
        });
        st.log("Đang mở trình duyệt để đăng nhập Google (OAuth 2.0 PKCE)...");
    }
    state.emit_state(&app_handle).await;

    app_handle
        .opener()
        .open_url(&pkce.auth_url, None::<&str>)
        .map_err(|e| format!("Không thể mở trình duyệt mặc định: {e}"))?;

    Ok(pkce.auth_url)
}

#[tauri::command]
pub async fn cancel_google_login(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    {
        let mut st = state.inner.lock().await;
        st.oauth_pending = false;
        st.pending_oauth = None;
        if let Some(tx) = st.oauth_shutdown.take() {
            let _ = tx.send(());
        }
        st.log("Đã hủy phiên đăng nhập Google");
    }
    state.emit_state(&app_handle).await;
    Ok(())
}

#[tauri::command]
pub async fn dev_login(
    app_handle: AppHandle,
    state: State<'_, AppState>,
    dev_sub: Option<String>,
) -> Result<(), String> {
    let (signal_url, device_id, device_name) = {
        let st = state.inner.lock().await;
        (
            st.signal_url.clone(),
            st.device_id.clone(),
            st.device_name.clone(),
        )
    };
    let raw = dev_sub
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "dev:owner".to_string());
    let token = if raw.starts_with("dev:") {
        raw
    } else {
        format!("dev:{}", raw.trim())
    };
    connect_and_spawn_reader(
        &state,
        &app_handle,
        &signal_url,
        &token,
        &device_id,
        &device_name,
        "dev",
        None,
        None,
    )
    .await
}

#[tauri::command]
pub async fn sign_out(app_handle: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    {
        let mut st = state.inner.lock().await;
        st.stop_client_process();
        st.stop_host_process();
        st.signed_in = false;
        st.auth_mode = "none".to_string();
        st.user_sub = None;
        st.user_email = None;
        st.saved_device_token = None;
        st.devices.clear();
        st.pair_qr = None;
        st.last_invite_code = None;
        st.last_error = None;
        st.signal_tx = None;
        st.persist();
        st.log("Đã đăng xuất khỏi Aether");
    }
    state.emit_state(&app_handle).await;
    Ok(())
}
