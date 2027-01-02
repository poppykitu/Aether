use crate::host_ipc::spawn_host_event_listener;
use crate::state::{ui_control_device_id, unix_now, url_encode, ActivePairQr, AppState};
use aether_nat::signaling_client::{SignalMsg, SignalReceiver, SignalSender, SignalingClient};
use aether_proto::AetherKeypair;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use tauri::AppHandle;
use tokio::sync::mpsc;

pub(crate) fn spawn_signal_io(
    app: AppState,
    handle: AppHandle,
    mut ws_tx: SignalSender,
    mut ws_rx: SignalReceiver,
) -> mpsc::UnboundedSender<SignalMsg> {
    let (tx, mut rx) = mpsc::unbounded_channel::<SignalMsg>();

    tokio::spawn(async move {
        let mut heartbeat = tokio::time::interval(std::time::Duration::from_secs(25));
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        heartbeat.tick().await;
        loop {
            tokio::select! {
                maybe_msg = rx.recv() => {
                    let Some(msg) = maybe_msg else {
                        break;
                    };
                    if ws_tx.send(&msg).await.is_err() {
                        break;
                    }
                }
                _ = heartbeat.tick() => {
                    if ws_tx.ping().await.is_err() {
                        break;
                    }
                }
            }
        }
    });

    tokio::spawn(async move {
        while let Ok(msg) = ws_rx.recv().await {
            {
                let mut st = app.inner.lock().await;
                match msg {
                    SignalMsg::PairQrCreated {
                        pair_token,
                        expires_in_secs,
                    } => {
                        let qr_payload = format!(
                            "aether://pair?signal={}&stun={}&token={}&host_id={}&host_name={}",
                            url_encode(&st.signal_url),
                            url_encode(&st.stun_url),
                            url_encode(&pair_token),
                            url_encode(&st.device_id),
                            url_encode(&st.device_name),
                        );
                        st.pair_qr = Some(ActivePairQr {
                            pair_token,
                            qr_payload,
                            expires_at_unix: unix_now() + expires_in_secs,
                        });
                        st.log(format!(
                            "Đã tạo mã QR ghép nối điện thoại (hết hạn sau {expires_in_secs}s)"
                        ));
                    }
                    SignalMsg::PeerPaired {
                        device_id,
                        device_name,
                    } => {
                        st.pair_qr = None;
                        st.log(format!(
                            "Đã liên kết điện thoại: {device_name} ({device_id})"
                        ));
                        if let Some(ref tx) = st.signal_tx {
                            let _ = tx.send(SignalMsg::ListDevices);
                        }
                    }
                    SignalMsg::DevicesUpdated { devices } => {
                        st.log(format!(
                            "Cập nhật danh sách: {} thiết bị online",
                            devices.len()
                        ));
                        st.devices = devices;
                    }
                    SignalMsg::InviteCreated { invite_code } => {
                        st.last_invite_code = Some(invite_code.clone());
                        st.log(format!("Đã tạo mã mời bạn bè: {invite_code}"));
                    }
                    SignalMsg::InvitesUpdated { invites } => {
                        st.invites = invites;
                    }
                    SignalMsg::IncomingConnect {
                        from_device_id,
                        from_user_sub,
                        session_id,
                        ..
                    } => {
                        st.log(format!(
                            "Yêu cầu kết nối từ {from_device_id} (sub={from_user_sub}, session={session_id})"
                        ));
                    }
                    SignalMsg::Error { message } => {
                        st.last_error = Some(message.clone());
                        st.log(format!("Lỗi Signaling: {message}"));
                    }
                    other => st.log(format!("SignalMsg: {other:?}")),
                }
            }
            app.emit_state(&handle).await;
        }

        let should_reconnect = {
            let mut st = app.inner.lock().await;
            st.signal_tx = None;
            if st.signed_in && st.saved_device_token.is_some() {
                st.log("Mất kết nối Signaling WebSocket — đang tự kết nối lại...");
                true
            } else {
                false
            }
        };
        if should_reconnect {
            app.emit_state(&handle).await;
            spawn_signal_reconnect(app, handle);
        }
    });

    tx
}

fn spawn_signal_reconnect(app: AppState, handle: AppHandle) {
    tokio::spawn(async move {
        let mut backoff_secs = 1u64;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(backoff_secs)).await;
            let params = {
                let st = app.inner.lock().await;
                if !st.signed_in || st.signal_tx.is_some() {
                    return;
                }
                let Some(tok) = st.saved_device_token.clone() else {
                    return;
                };
                (
                    st.signal_url.clone(),
                    tok,
                    st.device_id.clone(),
                    st.device_name.clone(),
                    st.auth_mode.clone(),
                    st.user_email.clone(),
                )
            };
            let (signal_url, tok, device_id, device_name, auth_mode, email) = params;
            match connect_and_spawn_reader(
                &app,
                &handle,
                &signal_url,
                &tok,
                &device_id,
                &device_name,
                &auth_mode,
                email,
                None,
            )
            .await
            {
                Ok(()) => return,
                Err(e) => {
                    let mut st = app.inner.lock().await;
                    if !st.signed_in {
                        return;
                    }
                    st.log(format!(
                        "Kết nối lại Signaling thất bại ({e}), thử lại sau {backoff_secs}s"
                    ));
                }
            }
            backoff_secs = (backoff_secs * 2).min(15);
        }
    });
}

#[allow(clippy::too_many_arguments)]
pub async fn connect_and_spawn_reader(
    app: &AppState,
    handle: &AppHandle,
    signal_url: &str,
    auth_token: &str,
    device_id: &str,
    device_name: &str,
    auth_mode: &str,
    email: Option<String>,
    persist_device_token: Option<String>,
) -> Result<(), String> {
    let kp = AetherKeypair::generate().map_err(|e| format!("Khởi tạo khóa thất bại: {e}"))?;
    let pub_b64 = B64.encode(&kp.public);
    let ui_dev_id = ui_control_device_id(device_id);
    let ui_dev_name = format!("{device_name} (UI)");
    let (client, user_sub, devices) = SignalingClient::connect_and_register(
        signal_url,
        auth_token,
        &ui_dev_id,
        &ui_dev_name,
        false,
        &pub_b64,
    )
    .await
    .map_err(|e| format!("Không thể kết nối máy chủ Signaling: {e}"))?;

    let (ws_tx, ws_rx) = client.into_split();
    let tx = spawn_signal_io(app.clone(), handle.clone(), ws_tx, ws_rx);

    {
        let mut st = app.inner.lock().await;
        if let Some(cancel) = st.login_ws_cancel.take() {
            let _ = cancel.send(());
        }
        st.login_qr = None;
        st.login_qr_loading = false;
        st.login_qr_error = None;
        st.signed_in = true;
        st.auth_mode = auth_mode.to_string();
        st.user_sub = Some(user_sub.clone());
        st.user_email = email;
        st.signal_url = signal_url.to_string();
        st.device_id = device_id.to_string();
        st.device_name = device_name.to_string();
        st.devices = devices.clone();
        st.signal_tx = Some(tx);
        st.last_error = None;
        if let Some(tok) = persist_device_token {
            st.saved_device_token = Some(tok);
        }
        st.persist();
        if let Some(ev_rx) = st.ensure_host_process(auth_token) {
            spawn_host_event_listener(ev_rx, app.clone(), handle.clone());
        }
        st.log(format!(
            "Đã đăng nhập ({auth_mode}) với tài khoản {user_sub} · {} thiết bị online",
            devices.len()
        ));
    }
    app.emit_state(handle).await;
    Ok(())
}
