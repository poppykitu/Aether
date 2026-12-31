use crate::host_ipc::spawn_host_event_listener;
use crate::oauth::{
    build_google_pkce_auth_url, fetch_google_client_id, spawn_oauth_callback_server,
};
use crate::state::{
    ui_client_device_id, ui_control_device_id, unix_now, url_encode, ActiveLoginQr, ActivePairQr,
    AppState, ClientSessionView, DisplayInfo, PendingOAuth, UiStateSnapshot,
};
use aether_client::{run_client, ClientConfig};
use aether_client_core::ConnectTarget;
use aether_nat::signaling_client::{SignalMsg, SignalReceiver, SignalSender, SignalingClient};
use aether_proto::{
    recommend_bitrate_for_link, AetherKeypair, ClientPermissions, NetworkProbeResult,
    StreamSettings,
};
use base64::{
    engine::general_purpose::{STANDARD as B64, URL_SAFE_NO_PAD},
    Engine,
};
use serde::Deserialize;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::{mpsc, oneshot, watch};

/// Close the desktop UI Realtime WebSocket after 60s without window focus (Free Tier friendly).
pub const REALTIME_UNFOCUS_CLOSE_SECS: u64 = 60;
const UI_REALTIME_HEARTBEAT_SECS: u64 = 25;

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

fn spawn_signal_io(
    app: AppState,
    handle: AppHandle,
    mut ws_tx: SignalSender,
    mut ws_rx: SignalReceiver,
) -> (mpsc::UnboundedSender<SignalMsg>, watch::Sender<bool>) {
    let (tx, mut rx) = mpsc::unbounded_channel::<SignalMsg>();
    let (cancel_tx, mut cancel_rx_writer) = watch::channel(false);
    let mut cancel_rx_reader = cancel_tx.subscribe();
    let mut heartbeat_tx = ws_tx.clone();

    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = cancel_rx_writer.changed() => {
                    if *cancel_rx_writer.borrow() {
                        ws_tx.close().await;
                        break;
                    }
                }
                maybe_msg = rx.recv() => {
                    let Some(msg) = maybe_msg else {
                        break;
                    };
                    if ws_tx.send(&msg).await.is_err() {
                        break;
                    }
                }
            }
        }
    });

    tokio::spawn(async move {
        let mut heartbeat =
            tokio::time::interval(std::time::Duration::from_secs(UI_REALTIME_HEARTBEAT_SECS));
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        heartbeat.tick().await;
        let mut cancelled = false;
        loop {
            let msg = tokio::select! {
                _ = cancel_rx_reader.changed() => {
                    if *cancel_rx_reader.borrow() {
                        cancelled = true;
                        break;
                    }
                    continue;
                }
                _ = heartbeat.tick() => {
                    if heartbeat_tx.ping().await.is_err() {
                        break;
                    }
                    continue;
                }
                res = ws_rx.recv_activity() => {
                    match res {
                        Ok(Some(m)) => m,
                        Ok(None) => continue,
                        Err(_) => break,
                    }
                }
            };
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
                            pair_token: pair_token.clone(),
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
                    other => {
                        st.log(format!("SignalMsg: {other:?}"));
                    }
                }
            }
            app.emit_state(&handle).await;
        }

        if cancelled {
            return;
        }

        let should_reconnect = {
            let mut st = app.inner.lock().await;
            st.signal_tx = None;
            st.signal_cancel = None;
            if st.signed_in && st.ui_focused && st.active_auth_token.is_some() {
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

    (tx, cancel_tx)
}

fn spawn_signal_reconnect(app: AppState, handle: AppHandle) {
    tokio::spawn(async move {
        let mut backoff_secs = 1u64;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(backoff_secs)).await;
            let params = {
                let st = app.inner.lock().await;
                if !st.signed_in || !st.ui_focused || st.signal_tx.is_some() {
                    return;
                }
                let Some(tok) = st
                    .active_auth_token
                    .clone()
                    .or_else(|| st.saved_device_token.clone())
                else {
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
                    if !st.signed_in || !st.ui_focused {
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

/// Manages focus-gated Supabase Realtime lifetime for the desktop UI client:
/// - Focused & signed in: opens Realtime WS immediately (cancelling any pending close timer).
/// - Unfocused / minimized to tray: schedules Realtime WS close after 60 seconds.
pub async fn handle_window_focus(app: AppState, handle: AppHandle, focused: bool) {
    let action = {
        let mut st = app.inner.lock().await;
        if st.ui_focused == focused {
            return;
        }
        st.ui_focused = focused;
        st.focus_gen = st.focus_gen.wrapping_add(1);
        let my_gen = st.focus_gen;

        if focused {
            if st.signed_in && st.signal_tx.is_none() {
                st.active_auth_token
                    .clone()
                    .or_else(|| st.saved_device_token.clone())
                    .map(|tok| {
                        (
                            my_gen,
                            st.signal_url.clone(),
                            tok,
                            st.device_id.clone(),
                            st.device_name.clone(),
                            st.auth_mode.clone(),
                            st.user_email.clone(),
                        )
                    })
            } else {
                None
            }
        } else if st.signed_in && st.signal_tx.is_some() {
            let app_timer = app.clone();
            let handle_timer = handle.clone();
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(REALTIME_UNFOCUS_CLOSE_SECS))
                    .await;
                let closed = {
                    let mut st = app_timer.inner.lock().await;
                    if st.focus_gen == my_gen && !st.ui_focused && st.signal_tx.is_some() {
                        st.close_ui_realtime(
                            "Đã đóng Realtime sau 60s mất focus (tiết kiệm quota Free Tier)",
                        );
                        true
                    } else {
                        false
                    }
                };
                if closed {
                    app_timer.emit_state(&handle_timer).await;
                }
            });
            None
        } else {
            None
        }
    };

    if let Some((_my_gen, signal_url, tok, device_id, device_name, auth_mode, email)) = action {
        if let Err(e) = connect_and_spawn_reader(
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
            let mut st = app.inner.lock().await;
            st.log(format!("Mở lại Realtime khi focus thất bại: {e}"));
        }
        app.emit_state(&handle).await;
    }
}

async fn ensure_ui_signal_tx(
    state: &AppState,
    handle: &AppHandle,
) -> Result<mpsc::UnboundedSender<SignalMsg>, String> {
    let reconnect_params = {
        let st = state.inner.lock().await;
        if let Some(ref tx) = st.signal_tx {
            return Ok(tx.clone());
        }
        if !st.signed_in {
            return Err("Chưa đăng nhập Signaling".to_string());
        }
        let tok = st
            .active_auth_token
            .clone()
            .or_else(|| st.saved_device_token.clone())
            .ok_or_else(|| "Chưa đăng nhập Signaling".to_string())?;
        (
            st.signal_url.clone(),
            tok,
            st.device_id.clone(),
            st.device_name.clone(),
            st.auth_mode.clone(),
            st.user_email.clone(),
        )
    };
    let (signal_url, tok, device_id, device_name, auth_mode, email) = reconnect_params;
    connect_and_spawn_reader(
        state,
        handle,
        &signal_url,
        &tok,
        &device_id,
        &device_name,
        &auth_mode,
        email,
        None,
    )
    .await?;
    state
        .inner
        .lock()
        .await
        .signal_tx
        .clone()
        .ok_or_else(|| "Chưa đăng nhập Signaling".to_string())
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
    let (tx, cancel_tx) = spawn_signal_io(app.clone(), handle.clone(), ws_tx, ws_rx);

    {
        let mut st = app.inner.lock().await;
        if let Some(cancel) = st.login_ws_cancel.take() {
            let _ = cancel.send(());
        }
        st.close_ui_realtime("");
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
        st.active_auth_token = Some(auth_token.to_string());
        st.signal_tx = Some(tx);
        st.signal_cancel = Some(cancel_tx);
        st.last_error = None;
        if let Some(tok) = persist_device_token {
            st.saved_device_token = Some(tok);
        }
        // If window lost focus while connecting, schedule auto-close after 60s.
        if !st.ui_focused {
            st.focus_gen = st.focus_gen.wrapping_add(1);
            let my_gen = st.focus_gen;
            let app_timer = app.clone();
            let handle_timer = handle.clone();
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(REALTIME_UNFOCUS_CLOSE_SECS))
                    .await;
                let closed = {
                    let mut st = app_timer.inner.lock().await;
                    if st.focus_gen == my_gen && !st.ui_focused && st.signal_tx.is_some() {
                        st.close_ui_realtime(
                            "Đã đóng Realtime sau 60s mất focus (tiết kiệm quota Free Tier)",
                        );
                        true
                    } else {
                        false
                    }
                };
                if closed {
                    app_timer.emit_state(&handle_timer).await;
                }
            });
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
            && aether_host::win_service::is_service_installed()
            && !aether_host::win_service::is_service_running();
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
        let _ = aether_host::win_service::restart_service();
        for _ in 0..15 {
            if aether_host::win_service::is_service_running() {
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

/// Zalo-style QR Login: opens an unauthenticated WebSocket to `aether-signaling`,
/// requests a 120s one-time `login_token`, and waits for a signed-in phone to approve it.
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
            {
                let mut st = state.inner.lock().await;
                st.login_qr_loading = false;
                st.login_qr_error = Some(msg.clone());
                st.log(msg.clone());
            }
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
        {
            let mut st = state.inner.lock().await;
            st.login_qr_loading = false;
            st.login_qr_error = Some(msg.clone());
        }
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
                "Server Signaling đang chạy phiên bản cũ chưa hỗ trợ QR Login. Hãy cập nhật aether-signaling hoặc đăng nhập bằng Google / Dev.".to_string()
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
        Ok(other) => {
            let msg = format!("Phản hồi không mong đợi từ máy chủ: {other:?}");
            let mut st = state.inner.lock().await;
            st.login_qr_loading = false;
            st.login_qr_error = Some(msg.clone());
            drop(st);
            state.emit_state(&app_handle).await;
            return Err(msg);
        }
        Err(e) => {
            let msg = format!("Lỗi nhận mã QR từ Signaling: {e}");
            let mut st = state.inner.lock().await;
            st.login_qr_loading = false;
            st.login_qr_error = Some(msg.clone());
            drop(st);
            state.emit_state(&app_handle).await;
            return Err(msg);
        }
    };

    let qr_payload = format!(
        "aether://login?signal={}&stun={}&token={}&device_id={}&device_name={}",
        url_encode(&signal_url),
        url_encode(&stun_url),
        url_encode(&login_token),
        url_encode(&device_id),
        url_encode(&device_name),
    );
    let expires_at_unix = unix_now() + expires_in_secs;

    let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();
    {
        let mut st = state.inner.lock().await;
        st.login_qr_loading = false;
        st.login_qr_error = None;
        st.login_qr = Some(ActiveLoginQr {
            login_token: login_token.clone(),
            qr_payload,
            expires_at_unix,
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
                _ = &mut cancel_rx => {
                    break;
                }
                res = ws_rx.recv() => {
                    match res {
                        Ok(msg) => {
                            match msg {
                                SignalMsg::LoginQrApproved {
                                    device_token,
                                    user_sub,
                                    devices,
                                } => {
                                    let (tx, cancel_tx) = spawn_signal_io(
                                        app_clone.clone(),
                                        handle_clone.clone(),
                                        ws_tx,
                                        ws_rx,
                                    );
                                    {
                                        let mut st = app_clone.inner.lock().await;
                                        st.close_ui_realtime("");
                                        st.login_qr = None;
                                        st.login_qr_loading = false;
                                        st.login_qr_error = None;
                                        st.login_ws_cancel = None;
                                        st.signed_in = true;
                                        st.auth_mode = "qr".to_string();
                                        st.user_sub = Some(user_sub.clone());
                                        st.devices = devices.clone();
                                        st.active_auth_token = Some(device_token.clone());
                                        st.signal_tx = Some(tx);
                                        st.signal_cancel = Some(cancel_tx);
                                        st.saved_device_token = Some(device_token.clone());
                                        st.last_error = None;
                                        st.persist();
                                        if !st.ui_focused {
                                            st.focus_gen = st.focus_gen.wrapping_add(1);
                                            let my_gen = st.focus_gen;
                                            let app_timer = app_clone.clone();
                                            let handle_timer = handle_clone.clone();
                                            tokio::spawn(async move {
                                                tokio::time::sleep(std::time::Duration::from_secs(
                                                    REALTIME_UNFOCUS_CLOSE_SECS,
                                                ))
                                                .await;
                                                let closed = {
                                                    let mut st = app_timer.inner.lock().await;
                                                    if st.focus_gen == my_gen
                                                        && !st.ui_focused
                                                        && st.signal_tx.is_some()
                                                    {
                                                        st.close_ui_realtime(
                                                            "Đã đóng Realtime sau 60s mất focus (tiết kiệm quota Free Tier)",
                                                        );
                                                        true
                                                    } else {
                                                        false
                                                    }
                                                };
                                                if closed {
                                                    app_timer.emit_state(&handle_timer).await;
                                                }
                                            });
                                        }
                                        if let Some(ev_rx) = st.ensure_host_process(&device_token)
                                        {
                                            spawn_host_event_listener(
                                                ev_rx,
                                                app_clone.clone(),
                                                handle_clone.clone(),
                                            );
                                        }
                                        st.log(format!(
                                            "Điện thoại đã duyệt đăng nhập QR! Tài khoản: {user_sub}"
                                        ));
                                    }
                                    app_clone.emit_state(&handle_clone).await;
                                    return;
                                }
                                SignalMsg::Error { message } => {
                                    {
                                        let mut st = app_clone.inner.lock().await;
                                        st.login_qr_error = Some(message.clone());
                                        st.log(format!("Lỗi QR Login: {message}"));
                                    }
                                    app_clone.emit_state(&handle_clone).await;
                                }
                                _ => {}
                            }
                        }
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
        }
    });

    Ok(state.inner.lock().await.snapshot())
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

    // Cancel any previous pending OAuth server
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
        st.active_auth_token = None;
        st.focus_gen = st.focus_gen.wrapping_add(1);
        st.devices.clear();
        st.pair_qr = None;
        st.last_invite_code = None;
        st.last_error = None;
        st.close_ui_realtime("");
        st.persist();
        st.log("Đã đăng xuất khỏi Aether");
    }
    state.emit_state(&app_handle).await;
    Ok(())
}

#[tauri::command]
pub async fn refresh_devices(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let tx = ensure_ui_signal_tx(&state, &app_handle).await?;
    let _ = tx.send(SignalMsg::ListDevices);
    Ok(())
}

#[tauri::command]
pub async fn create_pair_qr(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let tx = ensure_ui_signal_tx(&state, &app_handle).await?;
    let host_device_id = ui_control_device_id(&state.inner.lock().await.device_id);
    let _ = tx.send(SignalMsg::CreatePairQr { host_device_id });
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
    app_handle: AppHandle,
    state: State<'_, AppState>,
    payload: CreateInvitePayload,
) -> Result<(), String> {
    let tx = ensure_ui_signal_tx(&state, &app_handle).await?;
    let host_device_id = state.inner.lock().await.device_id.clone();
    let perms = build_invite_permissions(
        true,
        payload.mouse_kb,
        payload.gamepad,
        payload.mic,
        payload.clipboard,
    );
    let _ = tx.send(SignalMsg::CreateInvite {
        host_device_id,
        permissions: perms,
    });
    Ok(())
}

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
pub async fn relaunch_as_admin(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    {
        let mut st = state.inner.lock().await;
        st.stop_host_process();
    }
    if let Err(e) = crate::autostart::relaunch_as_admin() {
        let mut st = state.inner.lock().await;
        if let Some(tok) = st.saved_device_token.clone() {
            let _ = st.ensure_host_process(&tok);
        }
        st.last_error = Some(e.clone());
        st.log(e.clone());
        app_handle_emit_err(&state, &app_handle).await;
        return Err(e);
    }
    app_handle.exit(0);
    Ok(())
}

#[tauri::command]
pub async fn setup_automatic_system(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<UiStateSnapshot, String> {
    {
        let mut st = state.inner.lock().await;
        st.onboarding_system_prompted = true;
        st.persist();
        st.stop_host_process();
    }

    if let Err(e) = crate::autostart::set_auto_start_with_mode(true, true) {
        let mut st = state.inner.lock().await;
        st.log(format!("Không thể bật tự khởi động Admin: {e}"));
    } else {
        let mut st = state.inner.lock().await;
        st.auto_start = true;
        st.auto_start_admin = true;
        st.persist();
    }

    if let Err(e) = aether_host::win_service::install_and_start_service() {
        let mut st = state.inner.lock().await;
        if let Some(tok) = st.saved_device_token.clone() {
            if let Some(ev_rx) = st.ensure_host_process(&tok) {
                spawn_host_event_listener(ev_rx, state.inner().clone(), app_handle.clone());
            }
        }
        st.last_error = Some(e.clone());
        st.log(e.clone());
        drop(st);
        state.emit_state(&app_handle).await;
        return Err(e);
    }

    for _ in 0..20 {
        if aether_host::win_service::is_service_running() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }

    let snap = {
        let mut st = state.inner.lock().await;
        if let Some(tok) = st.saved_device_token.clone() {
            if let Some(ev_rx) = st.ensure_host_process(&tok) {
                spawn_host_event_listener(ev_rx, state.inner().clone(), app_handle.clone());
            }
        }
        st.log("Đã bật chế độ tự động hoàn toàn (Service SYSTEM + Auto-start Admin)");
        st.snapshot()
    };
    state.emit_state(&app_handle).await;
    Ok(snap)
}

#[tauri::command]
pub async fn dismiss_system_onboarding(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<UiStateSnapshot, String> {
    let snap = {
        let mut st = state.inner.lock().await;
        st.onboarding_system_prompted = true;
        st.persist();
        st.snapshot()
    };
    state.emit_state(&app_handle).await;
    Ok(snap)
}

#[tauri::command]
pub async fn install_system_service(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<UiStateSnapshot, String> {
    {
        let mut st = state.inner.lock().await;
        st.stop_host_process();
    }
    if let Err(e) = aether_host::win_service::install_and_start_service() {
        let mut st = state.inner.lock().await;
        if let Some(tok) = st.saved_device_token.clone() {
            if let Some(ev_rx) = st.ensure_host_process(&tok) {
                spawn_host_event_listener(ev_rx, state.inner().clone(), app_handle.clone());
            }
        }
        st.last_error = Some(e.clone());
        st.log(e.clone());
        drop(st);
        state.emit_state(&app_handle).await;
        return Err(e);
    }

    // Give Service Control Manager a brief moment to spawn the Session-1 SYSTEM child
    for _ in 0..15 {
        if aether_host::win_service::is_service_running() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }

    let snap = {
        let mut st = state.inner.lock().await;
        if let Some(tok) = st.saved_device_token.clone() {
            if let Some(ev_rx) = st.ensure_host_process(&tok) {
                spawn_host_event_listener(ev_rx, state.inner().clone(), app_handle.clone());
            }
        }
        st.log("Đã cài đặt và khởi chạy AetherService (quyền SYSTEM)");
        st.snapshot()
    };
    state.emit_state(&app_handle).await;
    Ok(snap)
}

#[tauri::command]
pub async fn restart_system_service(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<UiStateSnapshot, String> {
    {
        let mut st = state.inner.lock().await;
        st.stop_host_process();
    }
    if let Err(e) = aether_host::win_service::restart_service() {
        let mut st = state.inner.lock().await;
        st.last_error = Some(e.clone());
        st.log(e.clone());
        drop(st);
        state.emit_state(&app_handle).await;
        return Err(e);
    }
    for _ in 0..20 {
        if aether_host::win_service::is_service_running() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
    let snap = {
        let mut st = state.inner.lock().await;
        if let Some(tok) = st.saved_device_token.clone() {
            if let Some(ev_rx) = st.ensure_host_process(&tok) {
                spawn_host_event_listener(ev_rx, state.inner().clone(), app_handle.clone());
            }
        }
        st.log("Đã khởi động lại và đồng bộ AetherService (SYSTEM)");
        st.snapshot()
    };
    state.emit_state(&app_handle).await;
    Ok(snap)
}

#[tauri::command]
pub async fn uninstall_system_service(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<UiStateSnapshot, String> {
    {
        let mut st = state.inner.lock().await;
        st.stop_host_process();
    }
    if let Err(e) = aether_host::win_service::uninstall_service() {
        let mut st = state.inner.lock().await;
        st.last_error = Some(e.clone());
        st.log(e.clone());
        drop(st);
        state.emit_state(&app_handle).await;
        return Err(e);
    }
    let snap = {
        let mut st = state.inner.lock().await;
        if let Some(tok) = st.saved_device_token.clone() {
            if let Some(ev_rx) = st.ensure_host_process(&tok) {
                spawn_host_event_listener(ev_rx, state.inner().clone(), app_handle.clone());
            }
        }
        st.log("Đã gỡ bỏ AetherService hệ thống");
        st.snapshot()
    };
    state.emit_state(&app_handle).await;
    Ok(snap)
}

async fn app_handle_emit_err(state: &State<'_, AppState>, app_handle: &AppHandle) {
    state.emit_state(app_handle).await;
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
                if let Some(ev_rx) = st.ensure_host_process(&tok) {
                    spawn_host_event_listener(ev_rx, state.inner().clone(), app_handle.clone());
                }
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
        st.send_host_command(aether_proto::HostCommand::Approval {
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
    {
        let mut st = state.inner.lock().await;
        st.send_host_command(aether_proto::HostCommand::Disconnect {
            session_id,
            block: false,
        });
    }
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
    use std::sync::{atomic::AtomicBool, Arc};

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

    let handle_thread = app_handle.clone();
    let app_thread = state.inner().clone();

    let thread_handle = std::thread::Builder::new()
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
            let rt_handle = tauri::async_runtime::handle();
            rt_handle.spawn(async move {
                {
                    let mut st = app_thread.inner.lock().await;
                    st.client_thread = None;
                    st.client_stop = None;
                    st.client_session = None;
                    if let Some(msg) = err_msg {
                        st.last_error = Some(msg.clone());
                        st.log(format!("Lỗi PC Client: {msg}"));
                    } else {
                        st.log("Phiên PC Client đã đóng");
                    }
                }
                app_thread.emit_state(&handle_thread).await;
            });
        })
        .map_err(|e| format!("Không thể khởi chạy Aether Client: {e}"))?;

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
            "Đang kết nối PC → PC tới {target_device_name} ({target_device_id}, cùng tiến trình)"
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
    {
        let mut st = state.inner.lock().await;
        st.stop_client_process();
    }
    state.emit_state(&app_handle).await;
    Ok(())
}

#[tauri::command]
pub async fn list_invites(app_handle: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let tx = ensure_ui_signal_tx(&state, &app_handle).await?;
    let _ = tx.send(SignalMsg::ListInvites);
    Ok(())
}

#[tauri::command]
pub async fn revoke_invite(
    app_handle: AppHandle,
    state: State<'_, AppState>,
    invite_code: String,
) -> Result<(), String> {
    let tx = ensure_ui_signal_tx(&state, &app_handle).await?;
    let _ = tx.send(SignalMsg::RevokeInvite {
        invite_code: invite_code.clone(),
    });
    let mut st = state.inner.lock().await;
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
            if st.device_mode == "client" {
                return Err("Máy đang ở chế độ Chỉ Client. Hãy đổi sang Cả hai hoặc Chỉ Host trong Cài đặt.".into());
            }
            let Some(tok) = st.saved_device_token.clone() else {
                return Err("Cần đăng nhập trước khi bật Host.".into());
            };
            if let Some(ev_rx) = st.ensure_host_process(&tok) {
                spawn_host_event_listener(ev_rx, state.inner().clone(), app_handle.clone());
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

fn extract_host_port_from_url(url: &str) -> Option<(String, u16)> {
    let stripped = url
        .trim()
        .strip_prefix("wss://")
        .or_else(|| url.trim().strip_prefix("ws://"))
        .or_else(|| url.trim().strip_prefix("https://"))
        .or_else(|| url.trim().strip_prefix("http://"))
        .unwrap_or(url.trim());
    let default_port = if url.starts_with("wss://") || url.starts_with("https://") {
        443
    } else {
        80
    };
    let authority = stripped.split('/').next()?.trim();
    if authority.is_empty() {
        return None;
    }
    if let Some((h, p)) = authority.rsplit_once(':') {
        if let Ok(port) = p.parse::<u16>() {
            return Some((h.to_string(), port));
        }
    }
    Some((authority.to_string(), default_port))
}

fn is_private_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1" {
        return true;
    }
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        let [a, b, _, _] = ip.octets();
        return a == 10 || (a == 172 && (16..=31).contains(&b)) || (a == 192 && b == 168);
    }
    false
}

#[tauri::command]
pub async fn probe_network_quality(
    state: State<'_, AppState>,
) -> Result<NetworkProbeResult, String> {
    let (signal_url, live_stats, is_live_lan) = {
        let st = state.inner.lock().await;
        let lan = st
            .active_session
            .as_ref()
            .is_some_and(|s| s.route.to_lowercase().contains("lan"));
        (st.signal_url.clone(), st.session_stats.clone(), lan)
    };

    if let Some(stats) = live_stats {
        let loss_pct = (stats.loss_ppm as f32) / 10_000.0;
        let est_mbps = (stats.bitrate_kbps as f32) / 1000.0;
        let jitter = (stats.rtt_ms / 5).max(1);
        return Ok(recommend_bitrate_for_link(
            stats.rtt_ms,
            jitter,
            loss_pct,
            Some(est_mbps.max(if is_live_lan { 120.0 } else { 40.0 })),
            is_live_lan,
        ));
    }

    let (host, port) = extract_host_port_from_url(&signal_url)
        .ok_or_else(|| "Địa chỉ Signaling URL không hợp lệ để đo đường truyền".to_string())?;
    let is_lan = is_private_host(&host);
    let addr = format!("{host}:{port}");

    let mut samples_ms: Vec<u32> = Vec::with_capacity(5);
    let mut failed = 0u32;
    for _ in 0..5 {
        let start = std::time::Instant::now();
        let res = tokio::time::timeout(
            std::time::Duration::from_millis(1500),
            tokio::net::TcpStream::connect(&addr),
        )
        .await;
        match res {
            Ok(Ok(_stream)) => {
                samples_ms.push(start.elapsed().as_millis().max(1) as u32);
            }
            _ => {
                failed += 1;
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    }

    if samples_ms.is_empty() {
        return Ok(recommend_bitrate_for_link(
            150,
            40,
            100.0,
            Some(5.0),
            is_lan,
        ));
    }

    let sum: u32 = samples_ms.iter().sum();
    let avg_rtt = sum / (samples_ms.len() as u32);
    let mut jitter_acc: u32 = 0;
    for w in samples_ms.windows(2) {
        jitter_acc += w[0].abs_diff(w[1]);
    }
    let jitter_ms = if samples_ms.len() > 1 {
        jitter_acc / ((samples_ms.len() - 1) as u32)
    } else {
        1
    };
    let loss_pct = (failed as f32 / 5.0) * 100.0;
    let est_bw = if is_lan {
        Some(200.0)
    } else if avg_rtt <= 25 && loss_pct == 0.0 {
        Some(80.0)
    } else if avg_rtt <= 55 && loss_pct < 1.0 {
        Some(35.0)
    } else {
        Some(12.0)
    };

    Ok(recommend_bitrate_for_link(
        avg_rtt, jitter_ms, loss_pct, est_bw, is_lan,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_device_id_never_collides_with_host_or_ui() {
        let host = "win-lumi";
        let ui = ui_control_device_id(host);
        let client = ui_client_device_id(host);
        assert_ne!(client, host);
        assert_ne!(client, ui);
        assert_eq!(client, "win-lumi-client");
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

    #[test]
    fn close_ui_realtime_clears_tx_and_signals_cancel() {
        let mut st =
            crate::state::InnerState::from_config(crate::state::PersistedConfig::default(), None);
        let (tx, _rx) = mpsc::unbounded_channel();
        let (cancel_tx, cancel_rx) = watch::channel(false);
        st.signal_tx = Some(tx);
        st.signal_cancel = Some(cancel_tx);

        st.close_ui_realtime("closed-after-idle");
        assert!(st.signal_tx.is_none());
        assert!(st.signal_cancel.is_none());
        assert!(*cancel_rx.borrow());
        assert!(st.logs.iter().any(|l| l.contains("closed-after-idle")));
    }
}
