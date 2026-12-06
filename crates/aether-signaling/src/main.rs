use aether_nat::signaling_client::{DeviceRecord, SignalMsg};
use aether_nat::stun::build_stun_binding_response;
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
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use dashmap::DashMap;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    net::SocketAddr,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::{net::UdpSocket, sync::mpsc};
use tracing::{info, warn};
use uuid::Uuid;

const PAIR_QR_TTL_SECS: u64 = 120;
const DEVICE_TOKEN_TTL_SECS: u64 = 90 * 24 * 3600;

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        let digest = Sha256::digest(key);
        k[..32].copy_from_slice(&digest);
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k[i];
        opad[i] ^= k[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    outer.finalize().into()
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InviteRecord {
    pub invite_code: String,
    pub host_device_id: String,
    pub host_owner_sub: String,
    pub permissions: ClientPermissions,
}

#[derive(Debug, Clone)]
struct PairRecord {
    host_device_id: String,
    host_owner_sub: String,
    expires_at_unix: u64,
}

#[derive(Debug, Serialize, Deserialize)]
struct DeviceTokenPayload {
    sub: String,
    dev: String,
    exp: u64,
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

struct PeerConn {
    record: DeviceRecord,
    tx: mpsc::UnboundedSender<SignalMsg>,
}

#[derive(Clone)]
struct AppState {
    peers: Arc<DashMap<String, PeerConn>>,
    invites: Arc<DashMap<String, InviteRecord>>,
    pair_tokens: Arc<DashMap<String, PairRecord>>,
    auth_secret: Arc<Vec<u8>>,
    dev_mode: bool,
    http: reqwest::Client,
}

impl AppState {
    fn mint_device_token(&self, user_sub: &str, device_id: &str) -> String {
        let payload = DeviceTokenPayload {
            sub: user_sub.to_string(),
            dev: device_id.to_string(),
            exp: unix_now() + DEVICE_TOKEN_TTL_SECS,
        };
        let payload_b64 = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&payload).unwrap_or_default());
        let sig = hmac_sha256(&self.auth_secret, payload_b64.as_bytes());
        let sig_b64 = URL_SAFE_NO_PAD.encode(sig);
        format!("aether_dev:{payload_b64}.{sig_b64}")
    }

    fn verify_device_token(&self, token: &str) -> anyhow::Result<String> {
        let rest = token
            .strip_prefix("aether_dev:")
            .ok_or_else(|| anyhow::anyhow!("invalid device token prefix"))?;
        let (payload_b64, sig_b64) = rest
            .split_once('.')
            .ok_or_else(|| anyhow::anyhow!("malformed device token"))?;
        let sig = URL_SAFE_NO_PAD.decode(sig_b64)?;
        let expected = hmac_sha256(&self.auth_secret, payload_b64.as_bytes());
        if !ct_eq(&sig, &expected) {
            anyhow::bail!("device token signature mismatch");
        }
        let payload_bytes = URL_SAFE_NO_PAD.decode(payload_b64)?;
        let payload: DeviceTokenPayload = serde_json::from_slice(&payload_bytes)?;
        if payload.exp < unix_now() {
            anyhow::bail!("device token expired");
        }
        Ok(payload.sub)
    }

    async fn verify_auth_token(&self, token: &str) -> anyhow::Result<String> {
        if token.starts_with("aether_dev:") {
            return self.verify_device_token(token);
        }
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

        if let Ok(expected_auds) = std::env::var("GOOGLE_CLIENT_ID") {
            let allowed: Vec<&str> = expected_auds
                .split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect();
            if !allowed.is_empty() {
                let aud = resp.aud.as_deref().unwrap_or("");
                if !allowed.contains(&aud) {
                    anyhow::bail!("Google token audience mismatch");
                }
            }
        }
        Ok(resp.sub)
    }

    fn devices_for_owner(&self, owner_sub: &str) -> Vec<DeviceRecord> {
        self.peers
            .iter()
            .filter(|p| p.record.owner_sub == owner_sub)
            .map(|p| p.record.clone())
            .collect()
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

    let auth_secret = match std::env::var("AETHER_AUTH_SECRET") {
        Ok(s) if !s.is_empty() => s.into_bytes(),
        _ => {
            let random_key: [u8; 32] = rand::random();
            warn!("AETHER_AUTH_SECRET not set; generated ephemeral HMAC key for this run");
            random_key.to_vec()
        }
    };

    let state = AppState {
        peers: Arc::new(DashMap::new()),
        invites: Arc::new(DashMap::new()),
        pair_tokens: Arc::new(DashMap::new()),
        auth_secret: Arc::new(auth_secret),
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
    let mut buf = [0u8; 2048];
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
                            record,
                            tx: tx.clone(),
                        },
                    );
                    current_device_id = Some(device_id);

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
            SignalMsg::CreatePairQr { host_device_id } => {
                let Some(ref caller_id) = current_device_id else {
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
                        record,
                        tx: tx.clone(),
                    },
                );
                current_device_id = Some(device_id.clone());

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
                let Some(ref caller_id) = current_device_id else {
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
                profile,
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
                            profile,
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
                profile,
            } => {
                if let Some(target) = state.peers.get(&target_device_id) {
                    let _ = target.tx.send(SignalMsg::ConnectAnswer {
                        target_device_id: current_device_id.clone().unwrap_or_default(),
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
            pair_tokens: Arc::new(DashMap::new()),
            auth_secret: Arc::new(b"test-secret-key-32-bytes-long!!!".to_vec()),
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
                    profile: None,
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
                    profile: None,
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
                .unwrap()
                .into(),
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
                .unwrap()
                .into(),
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
                .unwrap()
                .into(),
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
                .unwrap()
                .into(),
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
                .unwrap()
                .into(),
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
}
