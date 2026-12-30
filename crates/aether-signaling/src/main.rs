mod http;
mod state;
mod stun;

use aether_nat::signaling_client::{DeviceRecord, InviteInfo, SignalMsg};
use aether_proto::ClientPermissions;
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::IntoResponse,
};
use dashmap::DashMap;
use futures_util::{SinkExt, StreamExt};
use http::build_router;
use state::{
    unix_now, AppState, InviteRecord, PairRecord, PeerConn, PendingLoginRecord, PAIR_QR_TTL_SECS,
};
use std::{net::SocketAddr, sync::Arc};
use stun::run_stun_server;
use tokio::sync::mpsc;
use tracing::{info, warn};
use uuid::Uuid;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()))
        .init();

    let cloud_run_port = std::env::var("PORT")
        .ok()
        .and_then(|p| p.trim().parse::<u16>().ok());
    let http_addr: SocketAddr = match std::env::var("AETHER_SIGNAL_ADDR") {
        Ok(addr) if !addr.trim().is_empty() => addr.parse()?,
        _ => match cloud_run_port {
            Some(port) => SocketAddr::from(([0, 0, 0, 0], port)),
            None => "0.0.0.0:8443".parse()?,
        },
    };
    let stun_addr: SocketAddr = std::env::var("AETHER_STUN_ADDR")
        .unwrap_or_else(|_| "0.0.0.0:3478".into())
        .parse()?;
    let enable_stun =
        cloud_run_port.is_none() && std::env::var("AETHER_DISABLE_STUN").as_deref() != Ok("1");

    let auth_secret = match std::env::var("AETHER_AUTH_SECRET") {
        Ok(s) if !s.is_empty() => s.into_bytes(),
        _ => {
            let random_key: [u8; 32] = rand::random();
            warn!("AETHER_AUTH_SECRET not set; generated ephemeral HMAC key for this run");
            random_key.to_vec()
        }
    };

    let env_opt = |k: &str| {
        std::env::var(k)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let state = AppState {
        peers: Arc::new(DashMap::new()),
        invites: Arc::new(DashMap::new()),
        pair_tokens: Arc::new(DashMap::new()),
        login_tokens: Arc::new(DashMap::new()),
        auth_secret: Arc::new(auth_secret),
        google_client_id: env_opt("GOOGLE_CLIENT_ID"),
        google_client_secret: env_opt("GOOGLE_CLIENT_SECRET"),
        google_web_client_id: env_opt("GOOGLE_WEB_CLIENT_ID"),
        google_android_client_id: env_opt("GOOGLE_ANDROID_CLIENT_ID"),
        #[cfg(test)]
        allow_test_dev_tokens: false,
        http: reqwest::Client::new(),
    };

    if enable_stun {
        tokio::spawn(run_stun_server(stun_addr));
    }

    let app = build_router(state);
    info!("aether-signaling listening on {http_addr} (stun_enabled={enable_stun}, stun={stun_addr}, dev_mode=false)");
    let listener = tokio::net::TcpListener::bind(http_addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

pub(crate) async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    static NEXT_CONN_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let conn_id = NEXT_CONN_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<SignalMsg>();

    let writer = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if let Ok(json) = serde_json::to_string(&msg) {
                if ws_tx.send(Message::Text(json)).await.is_err() {
                    break;
                }
            }
        }
    });

    let current_device_id: Arc<std::sync::Mutex<Option<String>>> =
        Arc::new(std::sync::Mutex::new(None));
    let mut pending_login_token: Option<String> = None;

    while let Some(Ok(frame)) = ws_rx.next().await {
        let text = match frame {
            Message::Text(t) => t,
            Message::Close(_) => break,
            _ => continue,
        };
        let Ok(msg) = serde_json::from_str::<SignalMsg>(&text) else {
            let _ = tx.send(SignalMsg::Error {
                message: "invalid JSON signal message".into(),
            });
            continue;
        };

        match msg {
            SignalMsg::Register {
                google_id_token,
                device_id,
                device_name,
                is_host,
                noise_public_key_b64,
            } => match state.verify_auth_token(&google_id_token).await {
                Ok(sub) => {
                    let record = DeviceRecord {
                        device_id: device_id.clone(),
                        device_name,
                        owner_sub: sub.clone(),
                        is_host,
                        noise_public_key_b64,
                    };
                    state.peers.insert(
                        device_id.clone(),
                        PeerConn {
                            conn_id,
                            record,
                            tx: tx.clone(),
                        },
                    );
                    *current_device_id.lock().unwrap() = Some(device_id);

                    let devices = state.devices_for_owner(&sub);
                    let _ = tx.send(SignalMsg::Registered {
                        user_sub: sub,
                        devices,
                    });
                }
                Err(e) => {
                    let _ = tx.send(SignalMsg::Error {
                        message: format!("auth failed: {e}"),
                    });
                }
            },
            SignalMsg::CreateLoginQr {
                device_id,
                device_name,
                is_host,
                noise_public_key_b64,
            } => {
                if let Some(old_token) = pending_login_token.take() {
                    state.login_tokens.remove(&old_token);
                }
                let login_token = format!("login_{}", Uuid::new_v4().simple());
                state.login_tokens.insert(
                    login_token.clone(),
                    PendingLoginRecord {
                        device_id,
                        device_name,
                        is_host,
                        noise_public_key_b64,
                        expires_at_unix: unix_now() + PAIR_QR_TTL_SECS,
                        tx: tx.clone(),
                        conn_id,
                        current_device_id: Arc::clone(&current_device_id),
                    },
                );
                pending_login_token = Some(login_token.clone());
                let _ = tx.send(SignalMsg::LoginQrCreated {
                    login_token,
                    expires_in_secs: PAIR_QR_TTL_SECS,
                });
            }
            SignalMsg::ApproveLoginQr { login_token } => {
                let caller_id = current_device_id.lock().unwrap().clone();
                let Some(ref caller_id) = caller_id else {
                    let _ = tx.send(SignalMsg::LoginQrResult {
                        ok: false,
                        device_id: String::new(),
                        device_name: String::new(),
                        message: "must be signed in to approve login QR".into(),
                    });
                    continue;
                };
                let Some(caller_sub) = state
                    .peers
                    .get(caller_id)
                    .map(|p| p.record.owner_sub.clone())
                else {
                    let _ = tx.send(SignalMsg::LoginQrResult {
                        ok: false,
                        device_id: String::new(),
                        device_name: String::new(),
                        message: "approver session not found".into(),
                    });
                    continue;
                };
                let Some((_, pending)) = state.login_tokens.remove(&login_token) else {
                    let _ = tx.send(SignalMsg::LoginQrResult {
                        ok: false,
                        device_id: String::new(),
                        device_name: String::new(),
                        message: "invalid or already used login QR token".into(),
                    });
                    continue;
                };
                if pending.expires_at_unix < unix_now() {
                    let _ = tx.send(SignalMsg::LoginQrResult {
                        ok: false,
                        device_id: pending.device_id,
                        device_name: pending.device_name,
                        message: "login QR token expired".into(),
                    });
                    continue;
                }

                let device_token = state.mint_device_token(&caller_sub, &pending.device_id);
                let record = DeviceRecord {
                    device_id: pending.device_id.clone(),
                    device_name: pending.device_name.clone(),
                    owner_sub: caller_sub.clone(),
                    is_host: pending.is_host,
                    noise_public_key_b64: pending.noise_public_key_b64,
                };
                state.peers.insert(
                    pending.device_id.clone(),
                    PeerConn {
                        conn_id: pending.conn_id,
                        record,
                        tx: pending.tx.clone(),
                    },
                );
                *pending.current_device_id.lock().unwrap() = Some(pending.device_id.clone());

                let devices = state.devices_for_owner(&caller_sub);
                let _ = pending.tx.send(SignalMsg::LoginQrApproved {
                    device_token,
                    user_sub: caller_sub,
                    devices: devices.clone(),
                });
                let _ = tx.send(SignalMsg::LoginQrResult {
                    ok: true,
                    device_id: pending.device_id,
                    device_name: pending.device_name,
                    message: "approved".into(),
                });
                let _ = tx.send(SignalMsg::DevicesUpdated { devices });
            }
            SignalMsg::CreatePairQr { host_device_id } => {
                let caller_id = current_device_id.lock().unwrap().clone();
                let Some(ref caller_id) = caller_id else {
                    let _ = tx.send(SignalMsg::Error {
                        message: "must register before creating pair QR".into(),
                    });
                    continue;
                };
                if caller_id != &host_device_id {
                    let _ = tx.send(SignalMsg::Error {
                        message: "host_device_id mismatch".into(),
                    });
                    continue;
                }
                let Some(peer) = state.peers.get(&host_device_id) else {
                    continue;
                };
                let pair_token = format!("qr_{}", Uuid::new_v4().simple());
                state.pair_tokens.insert(
                    pair_token.clone(),
                    PairRecord {
                        host_device_id,
                        host_owner_sub: peer.record.owner_sub.clone(),
                        expires_at_unix: unix_now() + PAIR_QR_TTL_SECS,
                    },
                );
                let _ = tx.send(SignalMsg::PairQrCreated {
                    pair_token,
                    expires_in_secs: PAIR_QR_TTL_SECS,
                });
            }
            SignalMsg::ClaimPairQr {
                pair_token,
                device_id,
                device_name,
                noise_public_key_b64,
            } => {
                let Some((_, pair)) = state.pair_tokens.remove(&pair_token) else {
                    let _ = tx.send(SignalMsg::Error {
                        message: "invalid or already used pair QR token".into(),
                    });
                    continue;
                };
                if pair.expires_at_unix < unix_now() {
                    let _ = tx.send(SignalMsg::Error {
                        message: "pair QR token expired".into(),
                    });
                    continue;
                }
                let device_token = state.mint_device_token(&pair.host_owner_sub, &device_id);
                let record = DeviceRecord {
                    device_id: device_id.clone(),
                    device_name: device_name.clone(),
                    owner_sub: pair.host_owner_sub.clone(),
                    is_host: false,
                    noise_public_key_b64,
                };
                state.peers.insert(
                    device_id.clone(),
                    PeerConn {
                        conn_id,
                        record,
                        tx: tx.clone(),
                    },
                );
                *current_device_id.lock().unwrap() = Some(device_id.clone());

                let devices = state.devices_for_owner(&pair.host_owner_sub);
                let _ = tx.send(SignalMsg::PairClaimed {
                    device_token,
                    user_sub: pair.host_owner_sub.clone(),
                    host_device_id: pair.host_device_id.clone(),
                    devices,
                });

                if let Some(host_peer) = state.peers.get(&pair.host_device_id) {
                    let _ = host_peer.tx.send(SignalMsg::PeerPaired {
                        device_id,
                        device_name,
                    });
                }
            }
            SignalMsg::ListDevices => {
                let caller_id = current_device_id.lock().unwrap().clone();
                let Some(ref caller_id) = caller_id else {
                    continue;
                };
                if let Some(caller) = state.peers.get(caller_id) {
                    let devices = state.devices_for_owner(&caller.record.owner_sub);
                    let _ = tx.send(SignalMsg::DevicesUpdated { devices });
                }
            }
            SignalMsg::CreateInvite {
                host_device_id,
                permissions,
            } => {
                let caller_id = current_device_id.lock().unwrap().clone();
                let caller_sub = caller_id
                    .as_deref()
                    .and_then(|id| state.peers.get(id).map(|p| p.record.owner_sub.clone()));
                if let (Some(owner_sub), Some(peer)) =
                    (caller_sub, state.peers.get(&host_device_id))
                {
                    if peer.record.owner_sub == owner_sub {
                        let invite_code = Uuid::new_v4().simple().to_string()[..10].to_string();
                        state.invites.insert(
                            invite_code.clone(),
                            InviteRecord {
                                invite_code: invite_code.clone(),
                                host_device_id,
                                host_owner_sub: owner_sub.clone(),
                                permissions,
                            },
                        );
                        let _ = tx.send(SignalMsg::InviteCreated { invite_code });
                        let invites = invites_for_owner(&state, &owner_sub);
                        let _ = tx.send(SignalMsg::InvitesUpdated { invites });
                    }
                }
            }
            SignalMsg::ListInvites => {
                let caller_id = current_device_id.lock().unwrap().clone();
                if let Some(caller) = caller_id.as_deref().and_then(|id| state.peers.get(id)) {
                    let invites = invites_for_owner(&state, &caller.record.owner_sub);
                    let _ = tx.send(SignalMsg::InvitesUpdated { invites });
                }
            }
            SignalMsg::RevokeInvite { invite_code } => {
                let caller_id = current_device_id.lock().unwrap().clone();
                if let Some(caller) = caller_id.as_deref().and_then(|id| state.peers.get(id)) {
                    let owner_sub = caller.record.owner_sub.clone();
                    let owned = state
                        .invites
                        .get(&invite_code)
                        .is_some_and(|inv| inv.host_owner_sub == owner_sub);
                    if owned {
                        state.invites.remove(&invite_code);
                    }
                    let invites = invites_for_owner(&state, &owner_sub);
                    let _ = tx.send(SignalMsg::InvitesUpdated { invites });
                }
            }
            SignalMsg::RemoveDevice { device_id } => {
                let caller_id = current_device_id.lock().unwrap().clone();
                if let Some(caller) = caller_id.as_deref().and_then(|id| state.peers.get(id)) {
                    let owner_sub = caller.record.owner_sub.clone();
                    let owned = state
                        .peers
                        .get(&device_id)
                        .is_some_and(|p| p.record.owner_sub == owner_sub);
                    if owned {
                        state.peers.remove(&device_id);
                    }
                    let devices = state.devices_for_owner(&owner_sub);
                    let _ = tx.send(SignalMsg::DevicesUpdated { devices });
                }
            }
            SignalMsg::ConnectRequest {
                target_device_id,
                invite_code,
                session_id,
                candidates,
                profile,
            } => {
                let caller_id = current_device_id.lock().unwrap().clone();
                let Some(ref caller_id) = caller_id else {
                    continue;
                };
                let Some(caller) = state.peers.get(caller_id) else {
                    continue;
                };
                let Some(target) = state.peers.get(&target_device_id) else {
                    let _ = tx.send(SignalMsg::Error {
                        message: "target device offline".into(),
                    });
                    continue;
                };

                let perms = if caller.record.owner_sub == target.record.owner_sub {
                    Some(ClientPermissions::OWNER_FULL)
                } else if let Some(code) = invite_code {
                    state
                        .invites
                        .get(&code)
                        .filter(|inv| inv.host_device_id == target_device_id)
                        .map(|inv| inv.permissions)
                } else {
                    None
                };

                match perms {
                    Some(permissions) => {
                        let _ = target.tx.send(SignalMsg::IncomingConnect {
                            from_device_id: caller.record.device_id.clone(),
                            from_user_sub: caller.record.owner_sub.clone(),
                            permissions,
                            session_id,
                            candidates,
                            noise_public_key_b64: caller.record.noise_public_key_b64.clone(),
                            profile,
                        });
                    }
                    None => {
                        let _ = tx.send(SignalMsg::Error {
                            message: "unauthorized: requires same Google account or valid invite"
                                .into(),
                        });
                    }
                }
            }
            SignalMsg::ConnectAnswer {
                target_device_id,
                session_id,
                accepted,
                candidates,
                noise_public_key_b64,
                profile,
            } => {
                if let Some(target) = state.peers.get(&target_device_id) {
                    let from_id = current_device_id
                        .lock()
                        .unwrap()
                        .clone()
                        .unwrap_or_default();
                    let _ = target.tx.send(SignalMsg::ConnectAnswer {
                        target_device_id: from_id,
                        session_id,
                        accepted,
                        candidates,
                        noise_public_key_b64,
                        profile,
                    });
                }
            }
            _ => {}
        }
    }

    if let Some(tok) = pending_login_token {
        state.login_tokens.remove(&tok);
    }
    let final_device_id = current_device_id.lock().unwrap().take();
    if let Some(id) = final_device_id {
        state.peers.remove_if(&id, |_, p| p.conn_id == conn_id);
    }
    writer.abort();
}

fn invites_for_owner(state: &AppState, owner_sub: &str) -> Vec<InviteInfo> {
    state
        .invites
        .iter()
        .filter(|e| e.value().host_owner_sub == owner_sub)
        .map(|e| InviteInfo {
            invite_code: e.value().invite_code.clone(),
            host_device_id: e.value().host_device_id.clone(),
            permissions: e.value().permissions,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_tungstenite::{connect_async, tungstenite::Message as WsMsg};

    async fn spawn_test_server() -> SocketAddr {
        let state = AppState {
            peers: Arc::new(DashMap::new()),
            invites: Arc::new(DashMap::new()),
            pair_tokens: Arc::new(DashMap::new()),
            login_tokens: Arc::new(DashMap::new()),
            auth_secret: Arc::new(b"test-secret-key-32-bytes-long!!!".to_vec()),
            google_client_id: None,
            google_client_secret: None,
            google_web_client_id: None,
            google_android_client_id: None,
            allow_test_dev_tokens: true,
            http: reqwest::Client::new(),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, build_router(state)).await.unwrap();
        });
        addr
    }

    async fn recv_signal<S>(ws: &mut S) -> SignalMsg
    where
        S: StreamExt<Item = Result<WsMsg, tokio_tungstenite::tungstenite::Error>> + Unpin,
    {
        while let Some(frame) = ws.next().await {
            if let Ok(WsMsg::Text(txt)) = frame {
                return serde_json::from_str(&txt).unwrap();
            }
        }
        panic!("WebSocket closed unexpectedly");
    }

    #[tokio::test]
    async fn same_account_and_friend_invite_signaling() {
        let addr = spawn_test_server().await;
        let url = format!("ws://{addr}/ws");

        let (mut host_ws, _) = connect_async(&url).await.unwrap();
        let (mut friend_ws, _) = connect_async(&url).await.unwrap();

        // 1. Register Host under Google sub "alice"
        host_ws
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::Register {
                    google_id_token: "dev:alice".into(),
                    device_id: "host-pc".into(),
                    device_name: "Alice-PC".into(),
                    is_host: true,
                    noise_public_key_b64: "host_pub_key".into(),
                })
                .unwrap(),
            ))
            .await
            .unwrap();
        assert!(matches!(
            recv_signal(&mut host_ws).await,
            SignalMsg::Registered { user_sub, .. } if user_sub == "alice"
        ));

        // 2. Register Friend under Google sub "bob"
        friend_ws
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::Register {
                    google_id_token: "dev:bob".into(),
                    device_id: "bob-android".into(),
                    device_name: "Bob-Phone".into(),
                    is_host: false,
                    noise_public_key_b64: "bob_pub_key".into(),
                })
                .unwrap(),
            ))
            .await
            .unwrap();
        assert!(matches!(
            recv_signal(&mut friend_ws).await,
            SignalMsg::Registered { user_sub, .. } if user_sub == "bob"
        ));

        // 3. Unauthorized cross-account connect without invite -> Error
        friend_ws
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::ConnectRequest {
                    target_device_id: "host-pc".into(),
                    invite_code: None,
                    session_id: 101,
                    candidates: vec![],
                    profile: None,
                })
                .unwrap(),
            ))
            .await
            .unwrap();
        assert!(matches!(
            recv_signal(&mut friend_ws).await,
            SignalMsg::Error { .. }
        ));

        // 4. Host creates Invite with VIEW_STREAM | GAMEPAD_INPUT
        let coop_perms = ClientPermissions::VIEW_STREAM | ClientPermissions::GAMEPAD_INPUT;
        host_ws
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::CreateInvite {
                    host_device_id: "host-pc".into(),
                    permissions: coop_perms,
                })
                .unwrap(),
            ))
            .await
            .unwrap();
        let invite_code = match recv_signal(&mut host_ws).await {
            SignalMsg::InviteCreated { invite_code } => invite_code,
            other => panic!("expected InviteCreated, got {other:?}"),
        };
        assert!(matches!(
            recv_signal(&mut host_ws).await,
            SignalMsg::InvitesUpdated { .. }
        ));

        // 5. Friend connects using invite_code -> Host receives IncomingConnect with coop_perms
        friend_ws
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::ConnectRequest {
                    target_device_id: "host-pc".into(),
                    invite_code: Some(invite_code),
                    session_id: 202,
                    candidates: vec![],
                    profile: None,
                })
                .unwrap(),
            ))
            .await
            .unwrap();
        match recv_signal(&mut host_ws).await {
            SignalMsg::IncomingConnect {
                from_device_id,
                permissions,
                session_id,
                ..
            } => {
                assert_eq!(from_device_id, "bob-android");
                assert_eq!(permissions, coop_perms);
                assert_eq!(session_id, 202);
            }
            other => panic!("expected IncomingConnect, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn qr_pairing_and_device_token_reconnect() {
        let addr = spawn_test_server().await;
        let url = format!("ws://{addr}/ws");

        let (mut host_ws, _) = connect_async(&url).await.unwrap();
        host_ws
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::Register {
                    google_id_token: "dev:alice".into(),
                    device_id: "host-pc".into(),
                    device_name: "Alice-PC".into(),
                    is_host: true,
                    noise_public_key_b64: "host_pub".into(),
                })
                .unwrap(),
            ))
            .await
            .unwrap();
        assert!(matches!(
            recv_signal(&mut host_ws).await,
            SignalMsg::Registered { user_sub, .. } if user_sub == "alice"
        ));

        // Host creates QR pair token
        host_ws
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::CreatePairQr {
                    host_device_id: "host-pc".into(),
                })
                .unwrap(),
            ))
            .await
            .unwrap();
        let pair_token = match recv_signal(&mut host_ws).await {
            SignalMsg::PairQrCreated { pair_token, .. } => pair_token,
            other => panic!("expected PairQrCreated, got {other:?}"),
        };

        // Android scans & claims QR
        let (mut android_ws, _) = connect_async(&url).await.unwrap();
        android_ws
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::ClaimPairQr {
                    pair_token: pair_token.clone(),
                    device_id: "pixel-9".into(),
                    device_name: "Pixel 9".into(),
                    noise_public_key_b64: "android_pub".into(),
                })
                .unwrap(),
            ))
            .await
            .unwrap();

        let device_token = match recv_signal(&mut android_ws).await {
            SignalMsg::PairClaimed {
                device_token,
                user_sub,
                host_device_id,
                ..
            } => {
                assert_eq!(user_sub, "alice");
                assert_eq!(host_device_id, "host-pc");
                device_token
            }
            other => panic!("expected PairClaimed, got {other:?}"),
        };

        // Host receives live PeerPaired notification
        assert!(matches!(
            recv_signal(&mut host_ws).await,
            SignalMsg::PeerPaired { device_id, .. } if device_id == "pixel-9"
        ));

        // Reusing the same QR token fails
        let (mut reuse_ws, _) = connect_async(&url).await.unwrap();
        reuse_ws
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::ClaimPairQr {
                    pair_token,
                    device_id: "evil-phone".into(),
                    device_name: "Evil".into(),
                    noise_public_key_b64: "".into(),
                })
                .unwrap(),
            ))
            .await
            .unwrap();
        assert!(matches!(
            recv_signal(&mut reuse_ws).await,
            SignalMsg::Error { .. }
        ));

        // Android reconnects later using the issued HMAC device_token
        drop(android_ws);
        let (mut android_ws2, _) = connect_async(&url).await.unwrap();
        android_ws2
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::Register {
                    google_id_token: device_token,
                    device_id: "pixel-9".into(),
                    device_name: "Pixel 9".into(),
                    is_host: false,
                    noise_public_key_b64: "android_pub".into(),
                })
                .unwrap(),
            ))
            .await
            .unwrap();
        match recv_signal(&mut android_ws2).await {
            SignalMsg::Registered { user_sub, devices } => {
                assert_eq!(user_sub, "alice");
                assert!(devices.iter().any(|d| d.device_id == "host-pc"));
            }
            other => panic!("expected Registered, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn qr_login_zalo_style_flow() {
        let addr = spawn_test_server().await;
        let url = format!("ws://{addr}/ws");

        // 1. Unauthenticated Windows PC opens WS and requests a login QR
        let (mut pc_ws, _) = connect_async(&url).await.unwrap();
        pc_ws
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::CreateLoginQr {
                    device_id: "win-desktop-01".into(),
                    device_name: "Gaming PC".into(),
                    is_host: true,
                    noise_public_key_b64: "pc_pub_key".into(),
                })
                .unwrap(),
            ))
            .await
            .unwrap();
        let login_token = match recv_signal(&mut pc_ws).await {
            SignalMsg::LoginQrCreated {
                login_token,
                expires_in_secs,
            } => {
                assert!(login_token.starts_with("login_"));
                assert!(expires_in_secs > 0);
                login_token
            }
            other => panic!("expected LoginQrCreated, got {other:?}"),
        };

        // 2. Signed-in Android phone registers and approves the login QR
        let (mut phone_ws, _) = connect_async(&url).await.unwrap();
        phone_ws
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::Register {
                    google_id_token: "dev:alice".into(),
                    device_id: "pixel-9".into(),
                    device_name: "Pixel 9".into(),
                    is_host: false,
                    noise_public_key_b64: "phone_pub_key".into(),
                })
                .unwrap(),
            ))
            .await
            .unwrap();
        assert!(matches!(
            recv_signal(&mut phone_ws).await,
            SignalMsg::Registered { user_sub, .. } if user_sub == "alice"
        ));

        phone_ws
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::ApproveLoginQr {
                    login_token: login_token.clone(),
                })
                .unwrap(),
            ))
            .await
            .unwrap();

        // Phone gets confirmation
        match recv_signal(&mut phone_ws).await {
            SignalMsg::LoginQrResult {
                ok,
                device_id,
                device_name,
                ..
            } => {
                assert!(ok);
                assert_eq!(device_id, "win-desktop-01");
                assert_eq!(device_name, "Gaming PC");
            }
            other => panic!("expected LoginQrResult, got {other:?}"),
        }

        // 3. Waiting Windows PC automatically receives LoginQrApproved with HMAC device_token
        let device_token = match recv_signal(&mut pc_ws).await {
            SignalMsg::LoginQrApproved {
                device_token,
                user_sub,
                devices,
            } => {
                assert_eq!(user_sub, "alice");
                assert!(device_token.starts_with("aether_dev:"));
                assert!(devices.iter().any(|d| d.device_id == "win-desktop-01"));
                device_token
            }
            other => panic!("expected LoginQrApproved, got {other:?}"),
        };

        // 4. Reusing the same login token fails
        phone_ws
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::ApproveLoginQr { login_token }).unwrap(),
            ))
            .await
            .unwrap();
        let next = recv_signal(&mut phone_ws).await;
        let reuse_res = match next {
            SignalMsg::DevicesUpdated { .. } => recv_signal(&mut phone_ws).await,
            other => other,
        };
        assert!(matches!(
            reuse_res,
            SignalMsg::LoginQrResult { ok: false, .. }
        ));

        // 5. PC can reconnect later using the issued persistent device_token
        drop(pc_ws);
        let (mut pc_ws2, _) = connect_async(&url).await.unwrap();
        pc_ws2
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::Register {
                    google_id_token: device_token,
                    device_id: "win-desktop-01".into(),
                    device_name: "Gaming PC".into(),
                    is_host: true,
                    noise_public_key_b64: "pc_pub_key".into(),
                })
                .unwrap(),
            ))
            .await
            .unwrap();
        assert!(matches!(
            recv_signal(&mut pc_ws2).await,
            SignalMsg::Registered { user_sub, .. } if user_sub == "alice"
        ));
    }

    #[tokio::test]
    async fn rejects_dev_token_when_dev_mode_disabled() {
        let state = AppState {
            peers: Arc::new(DashMap::new()),
            invites: Arc::new(DashMap::new()),
            pair_tokens: Arc::new(DashMap::new()),
            login_tokens: Arc::new(DashMap::new()),
            auth_secret: Arc::new(b"test-secret-key-32-bytes-long!!!".to_vec()),
            google_client_id: None,
            google_client_secret: None,
            google_web_client_id: None,
            google_android_client_id: None,
            allow_test_dev_tokens: false,
            http: reqwest::Client::new(),
        };
        let err = state.verify_auth_token("dev:alice").await.unwrap_err();
        assert!(err.to_string().contains("disabled"));
    }

    #[tokio::test]
    async fn create_list_and_revoke_invite() {
        let addr = spawn_test_server().await;
        let url = format!("ws://{addr}/ws");
        let (mut host_ws, _) = connect_async(&url).await.unwrap();

        host_ws
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::Register {
                    google_id_token: "dev:alice".into(),
                    device_id: "host-1".into(),
                    device_name: "Alice PC".into(),
                    is_host: true,
                    noise_public_key_b64: "pub1".into(),
                })
                .unwrap(),
            ))
            .await
            .unwrap();
        assert!(matches!(
            recv_signal(&mut host_ws).await,
            SignalMsg::Registered { .. }
        ));

        host_ws
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::CreateInvite {
                    host_device_id: "host-1".into(),
                    permissions: ClientPermissions::VIEW_STREAM,
                })
                .unwrap(),
            ))
            .await
            .unwrap();

        let code = match recv_signal(&mut host_ws).await {
            SignalMsg::InviteCreated { invite_code } => invite_code,
            other => panic!("expected InviteCreated, got {other:?}"),
        };
        match recv_signal(&mut host_ws).await {
            SignalMsg::InvitesUpdated { invites } => {
                assert_eq!(invites.len(), 1);
                assert_eq!(invites[0].invite_code, code);
            }
            other => panic!("expected InvitesUpdated, got {other:?}"),
        }

        host_ws
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::RevokeInvite { invite_code: code }).unwrap(),
            ))
            .await
            .unwrap();
        match recv_signal(&mut host_ws).await {
            SignalMsg::InvitesUpdated { invites } => {
                assert!(invites.is_empty());
            }
            other => panic!("expected InvitesUpdated after revoke, got {other:?}"),
        }
    }
}
