use crate::commands::signal_io::spawn_signal_io;
use crate::host_ipc::spawn_host_event_listener;
use crate::state::{ui_control_device_id, unix_now, url_encode, ActiveLoginQr, AppState, UiStateSnapshot};
use aether_nat::signaling_client::{SignalMsg, SignalingClient};
use aether_proto::AetherKeypair;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use tauri::{AppHandle, State};
use tokio::sync::oneshot;

/// Zalo-style QR Login: requests a 120s one-time `login_token` and waits for phone approval.
#[tauri::command]
pub async fn start_login_qr(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<UiStateSnapshot, String> {
    let (signal_url, stun_url, device_id, device_name) = {
        let mut st = state.inner.lock().await;
        if let Some(cancel) = st.login_ws_cancel.take() {
            let _ = cancel.send(());
        }
        st.login_qr = None;
        st.login_qr_loading = true;
        st.login_qr_error = None;
        (
            st.signal_url.clone(),
            st.stun_url.clone(),
            st.device_id.clone(),
            st.device_name.clone(),
        )
    };
    state.emit_state(&app_handle).await;

    let kp = AetherKeypair::generate().map_err(|e| format!("Keypair init failed: {e}"))?;
    let pub_b64 = B64.encode(&kp.public);
    let mut client = match SignalingClient::connect_only(&signal_url).await {
        Ok(c) => c,
        Err(e) => {
            let msg = format!("Không kết nối được Signaling ({signal_url}): {e}");
            let mut st = state.inner.lock().await;
            st.login_qr_loading = false;
            st.login_qr_error = Some(msg.clone());
            st.log(msg.clone());
            drop(st);
            state.emit_state(&app_handle).await;
            return Err(msg);
        }
    };

    if let Err(e) = client
        .send(&SignalMsg::CreateLoginQr {
            device_id: ui_control_device_id(&device_id),
            device_name: device_name.clone(),
            is_host: false,
            noise_public_key_b64: pub_b64,
        })
        .await
    {
        let msg = format!("Gửi yêu cầu mã QR thất bại: {e}");
        let mut st = state.inner.lock().await;
        st.login_qr_loading = false;
        st.login_qr_error = Some(msg.clone());
        drop(st);
        state.emit_state(&app_handle).await;
        return Err(msg);
    }

    let (login_token, expires_in_secs) = match client.recv().await {
        Ok(SignalMsg::LoginQrCreated {
            login_token,
            expires_in_secs,
        }) => (login_token, expires_in_secs),
        Ok(SignalMsg::Error { message }) => {
            let friendly = if message.contains("invalid JSON signal message") {
                "Server Signaling đang chạy phiên bản cũ chưa hỗ trợ QR Login.".to_string()
            } else {
                message
            };
            let mut st = state.inner.lock().await;
            st.login_qr_loading = false;
            st.login_qr_error = Some(friendly.clone());
            drop(st);
            state.emit_state(&app_handle).await;
            return Err(friendly);
        }
        Ok(other) => return Err(format!("Phản hồi không mong đợi từ máy chủ: {other:?}")),
        Err(e) => return Err(format!("Lỗi nhận mã QR từ Signaling: {e}")),
    };

    let qr_payload = format!(
        "aether://login?signal={}&stun={}&token={}&device_id={}&device_name={}",
        url_encode(&signal_url),
        url_encode(&stun_url),
        url_encode(&login_token),
        url_encode(&device_id),
        url_encode(&device_name),
    );
    let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();
    {
        let mut st = state.inner.lock().await;
        st.login_qr_loading = false;
        st.login_qr_error = None;
        st.login_qr = Some(ActiveLoginQr {
            login_token: login_token.clone(),
            qr_payload,
            expires_at_unix: unix_now() + expires_in_secs,
        });
        st.login_ws_cancel = Some(cancel_tx);
        st.log(format!(
            "Đã tạo mã QR đăng nhập ({login_token}, hiệu lực {expires_in_secs}s)"
        ));
    }
    state.emit_state(&app_handle).await;

    let app_clone = state.inner().clone();
    let handle_clone = app_handle.clone();
    let (ws_tx, mut ws_rx) = client.into_split();

    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut cancel_rx => break,
                res = ws_rx.recv() => match res {
                    Ok(SignalMsg::LoginQrApproved { device_token, user_sub, devices }) => {
                        let tx = spawn_signal_io(app_clone.clone(), handle_clone.clone(), ws_tx, ws_rx);
                        {
                            let mut st = app_clone.inner.lock().await;
                            st.login_qr = None;
                            st.login_qr_loading = false;
                            st.login_qr_error = None;
                            st.login_ws_cancel = None;
                            st.signed_in = true;
                            st.auth_mode = "qr".to_string();
                            st.user_sub = Some(user_sub.clone());
                            st.devices = devices;
                            st.signal_tx = Some(tx);
                            st.saved_device_token = Some(device_token.clone());
                            st.last_error = None;
                            st.persist();
                            if let Some(ev_rx) = st.ensure_host_process(&device_token) {
                                spawn_host_event_listener(ev_rx, app_clone.clone(), handle_clone.clone());
                            }
                            st.log(format!("Điện thoại đã duyệt đăng nhập QR! Tài khoản: {user_sub}"));
                        }
                        app_clone.emit_state(&handle_clone).await;
                        return;
                    }
                    Ok(SignalMsg::Error { message }) => {
                        let mut st = app_clone.inner.lock().await;
                        st.login_qr_error = Some(message.clone());
                        st.log(format!("Lỗi QR Login: {message}"));
                        drop(st);
                        app_clone.emit_state(&handle_clone).await;
                    }
                    Ok(_) => {}
                    Err(_) => {
                        let mut st = app_clone.inner.lock().await;
                        if !st.signed_in && st.login_qr.is_some() {
                            st.login_qr = None;
                            st.login_qr_error = Some("Kết nối chờ mã QR đã đóng. Bấm Tạo mã mới.".into());
                        }
                        drop(st);
                        app_clone.emit_state(&handle_clone).await;
                        break;
                    }
                }
            }
        }
    });

    Ok(state.inner.lock().await.snapshot())
}
