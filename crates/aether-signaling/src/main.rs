use aether_nat::stun::{build_stun_binding_response, IceCandidate};
use aether_proto::ClientPermissions;
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::IntoResponse,
    routing::get,
    Router,
};
use dashmap::DashMap;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::{net::SocketAddr, sync::Arc};
use tokio::{net::UdpSocket, sync::mpsc};
use tracing::{info, warn};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceRecord {
    pub device_id: String,
    pub device_name: String,
    pub owner_sub: String,
    pub is_host: bool,
    pub noise_public_key_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InviteRecord {
    pub invite_code: String,
    pub host_device_id: String,
    pub host_owner_sub: String,
    pub permissions: ClientPermissions,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SignalMsg {
    /// Client/Host authenticates on WebSocket connect
    Register {
        google_id_token: String,
        device_id: String,
        device_name: String,
        is_host: bool,
        noise_public_key_b64: String,
    },
    Registered {
        user_sub: String,
        devices: Vec<DeviceRecord>,
    },
    CreateInvite {
        host_device_id: String,
        permissions: ClientPermissions,
    },
    InviteCreated {
        invite_code: String,
    },
    ConnectRequest {
        target_device_id: String,
        invite_code: Option<String>,
        session_id: u32,
        candidates: Vec<IceCandidate>,
    },
    IncomingConnect {
        from_device_id: String,
        from_user_sub: String,
        permissions: ClientPermissions,
        session_id: u32,
        candidates: Vec<IceCandidate>,
        noise_public_key_b64: String,
    },
    ConnectAnswer {
        target_device_id: String,
        session_id: u32,
        accepted: bool,
        candidates: Vec<IceCandidate>,
        noise_public_key_b64: String,
    },
    Error {
        message: String,
    },
}

struct PeerConn {
    record: DeviceRecord,
    tx: mpsc::UnboundedSender<SignalMsg>,
}

#[derive(Clone)]
struct AppState {
    peers: Arc<DashMap<String, PeerConn>>,
    invites: Arc<DashMap<String, InviteRecord>>,
    dev_mode: bool,
    http: reqwest::Client,
}

impl AppState {
    async fn verify_google_token(&self, token: &str) -> anyhow::Result<String> {
        if self.dev_mode {
            // In dev mode, token format "dev:<sub_id>" or any string maps to a deterministic sub
            return Ok(token.strip_prefix("dev:").unwrap_or(token).to_string());
        }
        #[derive(Deserialize)]
        struct TokenInfo {
            sub: String,
            aud: Option<String>,
        }
        let resp: TokenInfo = self
            .http
            .get("https://oauth2.googleapis.com/tokeninfo")
            .query(&[("id_token", token)])
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        if let Ok(expected_aud) = std::env::var("GOOGLE_CLIENT_ID") {
            if resp.aud.as_deref() != Some(&expected_aud) {
                anyhow::bail!("Google token audience mismatch");
            }
        }
        Ok(resp.sub)
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()))
        .init();

    let dev_mode = std::env::var("AETHER_DEV_MODE").as_deref() == Ok("1");
    let http_addr: SocketAddr = std::env::var("AETHER_SIGNAL_ADDR")
        .unwrap_or_else(|_| "0.0.0.0:8443".into())
        .parse()?;
    let stun_addr: SocketAddr = std::env::var("AETHER_STUN_ADDR")
        .unwrap_or_else(|_| "0.0.0.0:3478".into())
        .parse()?;

    let state = AppState {
        peers: Arc::new(DashMap::new()),
        invites: Arc::new(DashMap::new()),
        dev_mode,
        http: reqwest::Client::new(),
    };

    // Spawn lightweight built-in STUN server on UDP :3478 (ideal for GCP e2-micro)
    tokio::spawn(run_stun_server(stun_addr));

    let app = build_router(state);

    info!("aether-signaling listening on {http_addr} (STUN on {stun_addr}, dev_mode={dev_mode})");
    let listener = tokio::net::TcpListener::bind(http_addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/ws", get(ws_handler))
        .with_state(state)
}

async fn run_stun_server(addr: SocketAddr) {
    let Ok(sock) = UdpSocket::bind(addr).await else {
        warn!("Failed to bind STUN UDP socket on {addr}");
        return;
    };
    let mut buf = [0u8; 512];
    loop {
        if let Ok((len, peer)) = sock.recv_from(&mut buf).await {
            if len >= 20 && buf[0] == 0x00 && buf[1] == 0x01 {
                let mut tx_id = [0u8; 12];
                tx_id.copy_from_slice(&buf[8..20]);
                let resp = build_stun_binding_response(&tx_id, peer);
                let _ = sock.send_to(&resp, peer).await;
            }
        }
    }
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<SignalMsg>();

    let writer = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if let Ok(json) = serde_json::to_string(&msg) {
                if ws_tx.send(Message::Text(json.into())).await.is_err() {
                    break;
                }
            }
        }
    });

    let mut current_device_id: Option<String> = None;

    while let Some(Ok(Message::Text(text))) = ws_rx.next().await {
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
            } => match state.verify_google_token(&google_id_token).await {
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
                            record,
                            tx: tx.clone(),
                        },
                    );
                    current_device_id = Some(device_id);

                    let devices: Vec<DeviceRecord> = state
                        .peers
                        .iter()
                        .filter(|p| p.record.owner_sub == sub)
                        .map(|p| p.record.clone())
                        .collect();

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
            SignalMsg::CreateInvite {
                host_device_id,
                permissions,
            } => {
                if let Some(peer) = state.peers.get(&host_device_id) {
                    let invite_code = Uuid::new_v4().simple().to_string()[..10].to_string();
                    state.invites.insert(
                        invite_code.clone(),
                        InviteRecord {
                            invite_code: invite_code.clone(),
                            host_device_id,
                            host_owner_sub: peer.record.owner_sub.clone(),
                            permissions,
                        },
                    );
                    let _ = tx.send(SignalMsg::InviteCreated { invite_code });
                }
            }
            SignalMsg::ConnectRequest {
                target_device_id,
                invite_code,
                session_id,
                candidates,
            } => {
                let Some(ref caller_id) = current_device_id else {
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
                        });
                    }
                    None => {
                        let _ = tx.send(SignalMsg::Error {
                            message: "unauthorized: requires same Google account or valid invite".into(),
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
            } => {
                if let Some(target) = state.peers.get(&target_device_id) {
                    let _ = target.tx.send(SignalMsg::ConnectAnswer {
                        target_device_id: current_device_id.clone().unwrap_or_default(),
                        session_id,
                        accepted,
                        candidates,
                        noise_public_key_b64,
                    });
                }
            }
            _ => {}
        }
    }

    if let Some(id) = current_device_id {
        state.peers.remove(&id);
    }
    writer.abort();
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_tungstenite::{connect_async, tungstenite::Message as WsMsg};

    async fn spawn_test_server() -> SocketAddr {
        let state = AppState {
            peers: Arc::new(DashMap::new()),
            invites: Arc::new(DashMap::new()),
            dev_mode: true,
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
        while let Some(Ok(WsMsg::Text(txt))) = ws.next().await {
            return serde_json::from_str(&txt).unwrap();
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
                .unwrap()
                .into(),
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
                .unwrap()
                .into(),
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
                })
                .unwrap()
                .into(),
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
                .unwrap()
                .into(),
            ))
            .await
            .unwrap();
        let invite_code = match recv_signal(&mut host_ws).await {
            SignalMsg::InviteCreated { invite_code } => invite_code,
            other => panic!("expected InviteCreated, got {other:?}"),
        };

        // 5. Friend connects using invite_code -> Host receives IncomingConnect with coop_perms
        friend_ws
            .send(WsMsg::Text(
                serde_json::to_string(&SignalMsg::ConnectRequest {
                    target_device_id: "host-pc".into(),
                    invite_code: Some(invite_code),
                    session_id: 202,
                    candidates: vec![],
                })
                .unwrap()
                .into(),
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
}
