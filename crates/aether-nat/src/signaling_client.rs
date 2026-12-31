use crate::stun::{IceCandidate, PeerNetworkProfile};
use aether_proto::ClientPermissions;
use futures_util::{
    stream::{SplitSink, SplitStream},
    SinkExt, StreamExt,
};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::sync::{mpsc, Mutex};
use tokio_tungstenite::{
    connect_async, tungstenite::Message as WsMsg, MaybeTlsStream, WebSocketStream,
};

pub const DEFAULT_SUPABASE_URL: &str = "https://bwfoyyxgiqpsdjkfniml.supabase.co";
pub const DEFAULT_SUPABASE_ANON_KEY: &str = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJpc3MiOiJzdXBhYmFzZSIsInJlZiI6ImJ3Zm95eXhnaXFwc2Rqa2ZuaW1sIiwicm9sZSI6ImFub24iLCJpYXQiOjE3OTc0MDYwMjYsImV4cCI6MjExMjk4MjAyNn0.oLeqfoi7Mavpsv6-nf1wr0hYA5_Xvb_6S_qdtyKD_80";

pub type WsSink = SplitSink<WebSocketStream<MaybeTlsStream<TcpStream>>, WsMsg>;
pub type WsStream = SplitStream<WebSocketStream<MaybeTlsStream<TcpStream>>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceRecord {
    pub device_id: String,
    pub device_name: String,
    pub owner_sub: String,
    pub is_host: bool,
    pub noise_public_key_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InviteInfo {
    pub invite_code: String,
    pub host_device_id: String,
    pub permissions: ClientPermissions,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum SignalMsg {
    Register {
        #[serde(alias = "auth_token")]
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
    CreatePairQr {
        host_device_id: String,
    },
    PairQrCreated {
        pair_token: String,
        expires_in_secs: u64,
    },
    ClaimPairQr {
        pair_token: String,
        device_id: String,
        device_name: String,
        noise_public_key_b64: String,
    },
    PairClaimed {
        device_token: String,
        user_sub: String,
        host_device_id: String,
        devices: Vec<DeviceRecord>,
    },
    PeerPaired {
        device_id: String,
        device_name: String,
    },
    /// Unauthenticated device (e.g. Windows PC) requests a Zalo-style login QR
    CreateLoginQr {
        device_id: String,
        device_name: String,
        is_host: bool,
        noise_public_key_b64: String,
    },
    LoginQrCreated {
        login_token: String,
        expires_in_secs: u64,
    },
    /// Authenticated device (e.g. Android phone) approves a pending login QR
    ApproveLoginQr {
        login_token: String,
    },
    /// Pushed to the waiting PC once approved by the phone
    LoginQrApproved {
        device_token: String,
        user_sub: String,
        devices: Vec<DeviceRecord>,
    },
    /// Confirmation sent back to the approving phone
    LoginQrResult {
        ok: bool,
        device_id: String,
        device_name: String,
        message: String,
    },
    ListDevices,
    DevicesUpdated {
        devices: Vec<DeviceRecord>,
    },
    CreateInvite {
        host_device_id: String,
        permissions: ClientPermissions,
    },
    InviteCreated {
        invite_code: String,
    },
    ListInvites,
    InvitesUpdated {
        invites: Vec<InviteInfo>,
    },
    RevokeInvite {
        invite_code: String,
    },
    RemoveDevice {
        device_id: String,
    },
    ConnectRequest {
        target_device_id: String,
        invite_code: Option<String>,
        session_id: u32,
        candidates: Vec<IceCandidate>,
        #[serde(default)]
        profile: Option<PeerNetworkProfile>,
    },
    IncomingConnect {
        from_device_id: String,
        from_user_sub: String,
        permissions: ClientPermissions,
        session_id: u32,
        candidates: Vec<IceCandidate>,
        noise_public_key_b64: String,
        #[serde(default)]
        profile: Option<PeerNetworkProfile>,
    },
    ConnectAnswer {
        target_device_id: String,
        session_id: u32,
        accepted: bool,
        candidates: Vec<IceCandidate>,
        noise_public_key_b64: String,
        #[serde(default)]
        profile: Option<PeerNetworkProfile>,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Default)]
struct SupabaseSession {
    auth_token: String,
    device_id: String,
    ref_counter: u64,
}

impl SupabaseSession {
    fn next_ref(&mut self) -> String {
        self.ref_counter += 1;
        self.ref_counter.to_string()
    }
}

fn parse_supabase_url(url: &str) -> Option<(String, String)> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://") {
        return None;
    }
    let (base, query) = match trimmed.split_once('?') {
        Some((b, q)) => (b.trim_end_matches('/'), Some(q)),
        None => (trimmed.trim_end_matches('/'), None),
    };
    let anon_key = query
        .and_then(|q| {
            q.split('&')
                .find_map(|pair| pair.strip_prefix("apikey="))
                .map(|s| s.to_string())
        })
        .or_else(|| {
            std::env::var("AETHER_SUPABASE_ANON_KEY")
                .ok()
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| DEFAULT_SUPABASE_ANON_KEY.to_string());
    Some((base.to_string(), anon_key))
}

fn supabase_realtime_ws_url(base_url: &str, anon_key: &str) -> String {
    let ws_base = if let Some(rest) = base_url.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base_url.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        base_url.to_string()
    };
    format!("{ws_base}/realtime/v1/websocket?apikey={anon_key}&vsn=1.0.0")
}

fn shared_http_client() -> reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .tcp_nodelay(true)
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(8))
                .pool_idle_timeout(Duration::from_secs(90))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new())
        })
        .clone()
}

async fn phx_join(
    ws_tx: &Arc<Mutex<WsSink>>,
    session: &Arc<Mutex<SupabaseSession>>,
    topic: &str,
) -> anyhow::Result<String> {
    let ref_id = {
        let mut st = session.lock().await;
        st.next_ref()
    };
    let join = serde_json::json!({
        "topic": topic,
        "event": "phx_join",
        "payload": {
            "config": {
                "broadcast": { "self": false }
            }
        },
        "ref": ref_id,
    });
    ws_tx
        .lock()
        .await
        .send(WsMsg::Text(join.to_string()))
        .await?;
    Ok(ref_id)
}

async fn wait_phx_join_ok(
    ws_rx: &mut WsStream,
    join_ref: &str,
    buffered: &mut VecDeque<SignalMsg>,
    timeout: Duration,
) {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
        if rem.is_zero() {
            tracing::warn!("Supabase phx_join ack timeout (ref={join_ref})");
            return;
        }
        let frame = match tokio::time::timeout(rem, ws_rx.next()).await {
            Ok(Some(Ok(f))) => f,
            _ => return,
        };
        if let WsMsg::Text(txt) = frame {
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) else {
                continue;
            };
            let event = val.get("event").and_then(|v| v.as_str()).unwrap_or("");
            if event == "phx_reply" && val.get("ref").and_then(|v| v.as_str()) == Some(join_ref) {
                return;
            }
            if event == "broadcast" {
                if let Some(payload) = val.get("payload").and_then(|p| p.get("payload")) {
                    if let Ok(msg) = serde_json::from_value::<SignalMsg>(payload.clone()) {
                        buffered.push_back(msg);
                    }
                }
            }
        }
    }
}

async fn broadcast_realtime(
    http: &reqwest::Client,
    base_url: &str,
    anon_key: &str,
    topic: &str,
    event: &str,
    payload: serde_json::Value,
) -> anyhow::Result<()> {
    let url = format!("{base_url}/realtime/v1/api/broadcast");
    let body = serde_json::json!({
        "messages": [{
            "topic": topic,
            "event": event,
            "payload": payload,
        }]
    });
    let resp = http
        .post(&url)
        .header("apikey", anon_key)
        .header("Authorization", format!("Bearer {anon_key}"))
        .json(&body)
        .send()
        .await?;
    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        anyhow::bail!("realtime broadcast error ({status}): {text}");
    }
    Ok(())
}

async fn call_edge_fn(
    http: &reqwest::Client,
    base_url: &str,
    anon_key: &str,
    body: serde_json::Value,
) -> anyhow::Result<serde_json::Value> {
    let url = format!("{base_url}/functions/v1/signaling-api");
    let resp = http
        .post(&url)
        .header("apikey", anon_key)
        .header("Authorization", format!("Bearer {anon_key}"))
        .json(&body)
        .send()
        .await?;
    let status = resp.status();
    let val: serde_json::Value = resp.json().await?;
    if !status.is_success() {
        if let Some(msg) = val.get("message").and_then(|v| v.as_str()) {
            anyhow::bail!("signaling-api error ({status}): {msg}");
        }
        anyhow::bail!("signaling-api error ({status}): {val}");
    }
    Ok(val)
}

#[derive(Clone)]
pub struct SignalSender {
    inner: SenderInner,
}

#[derive(Clone)]
enum SenderInner {
    Legacy(Arc<Mutex<WsSink>>),
    Supabase {
        base_url: String,
        anon_key: String,
        http: reqwest::Client,
        session: Arc<Mutex<SupabaseSession>>,
        ws_tx: Arc<Mutex<WsSink>>,
        pending_tx: mpsc::UnboundedSender<SignalMsg>,
    },
}

impl SignalSender {
    pub async fn send(&mut self, msg: &SignalMsg) -> anyhow::Result<()> {
        match &self.inner {
            SenderInner::Legacy(ws_tx) => {
                ws_tx
                    .lock()
                    .await
                    .send(WsMsg::Text(serde_json::to_string(msg)?))
                    .await?;
                Ok(())
            }
            SenderInner::Supabase {
                base_url,
                anon_key,
                http,
                session,
                ws_tx,
                pending_tx,
            } => {
                let (auth_token, from_device_id) = {
                    let st = session.lock().await;
                    (st.auth_token.clone(), st.device_id.clone())
                };
                match msg {
                    SignalMsg::ListDevices => {
                        let val = call_edge_fn(
                            http,
                            base_url,
                            anon_key,
                            serde_json::json!({
                                "action": "list_devices",
                                "auth_token": auth_token,
                            }),
                        )
                        .await?;
                        let reply: SignalMsg = serde_json::from_value(val)?;
                        let _ = pending_tx.send(reply);
                    }
                    SignalMsg::RemoveDevice { device_id } => {
                        let val = call_edge_fn(
                            http,
                            base_url,
                            anon_key,
                            serde_json::json!({
                                "action": "remove_device",
                                "auth_token": auth_token,
                                "device_id": device_id,
                            }),
                        )
                        .await?;
                        let reply: SignalMsg = serde_json::from_value(val)?;
                        let _ = pending_tx.send(reply);
                    }
                    SignalMsg::CreatePairQr { host_device_id } => {
                        let val = call_edge_fn(
                            http,
                            base_url,
                            anon_key,
                            serde_json::json!({
                                "action": "create_pair_qr",
                                "auth_token": auth_token,
                                "host_device_id": host_device_id,
                            }),
                        )
                        .await?;
                        let reply: SignalMsg = serde_json::from_value(val)?;
                        let _ = pending_tx.send(reply);
                    }
                    SignalMsg::ClaimPairQr {
                        pair_token,
                        device_id,
                        device_name,
                        noise_public_key_b64,
                    } => {
                        let val = call_edge_fn(
                            http,
                            base_url,
                            anon_key,
                            serde_json::json!({
                                "action": "claim_pair_qr",
                                "pair_token": pair_token,
                                "device_id": device_id,
                                "device_name": device_name,
                                "noise_public_key_b64": noise_public_key_b64,
                            }),
                        )
                        .await?;
                        let reply: SignalMsg = serde_json::from_value(val)?;
                        let _ = pending_tx.send(reply);
                    }
                    SignalMsg::CreateLoginQr {
                        device_id,
                        device_name,
                        is_host,
                        noise_public_key_b64,
                    } => {
                        {
                            let mut st = session.lock().await;
                            st.device_id = device_id.clone();
                        }
                        let val = call_edge_fn(
                            http,
                            base_url,
                            anon_key,
                            serde_json::json!({
                                "action": "create_login_qr",
                                "device_id": device_id,
                                "device_name": device_name,
                                "is_host": is_host,
                                "noise_public_key_b64": noise_public_key_b64,
                            }),
                        )
                        .await?;
                        let reply: SignalMsg = serde_json::from_value(val)?;
                        if let SignalMsg::LoginQrCreated {
                            ref login_token, ..
                        } = reply
                        {
                            phx_join(
                                ws_tx,
                                session,
                                &format!("realtime:aether:login:{login_token}"),
                            )
                            .await?;
                        }
                        let _ = pending_tx.send(reply);
                    }
                    SignalMsg::ApproveLoginQr { login_token } => {
                        let val = call_edge_fn(
                            http,
                            base_url,
                            anon_key,
                            serde_json::json!({
                                "action": "approve_login_qr",
                                "auth_token": auth_token,
                                "login_token": login_token,
                            }),
                        )
                        .await?;
                        let reply: SignalMsg = serde_json::from_value(val)?;
                        let _ = pending_tx.send(reply);
                    }
                    SignalMsg::CreateInvite {
                        host_device_id,
                        permissions,
                    } => {
                        let val = call_edge_fn(
                            http,
                            base_url,
                            anon_key,
                            serde_json::json!({
                                "action": "create_invite",
                                "auth_token": auth_token,
                                "host_device_id": host_device_id,
                                "permissions": permissions,
                            }),
                        )
                        .await?;
                        let reply: SignalMsg = serde_json::from_value(val)?;
                        let _ = pending_tx.send(reply);
                    }
                    SignalMsg::ListInvites => {
                        let val = call_edge_fn(
                            http,
                            base_url,
                            anon_key,
                            serde_json::json!({
                                "action": "list_invites",
                                "auth_token": auth_token,
                            }),
                        )
                        .await?;
                        let reply: SignalMsg = serde_json::from_value(val)?;
                        let _ = pending_tx.send(reply);
                    }
                    SignalMsg::RevokeInvite { invite_code } => {
                        let val = call_edge_fn(
                            http,
                            base_url,
                            anon_key,
                            serde_json::json!({
                                "action": "revoke_invite",
                                "auth_token": auth_token,
                                "invite_code": invite_code,
                            }),
                        )
                        .await?;
                        let reply: SignalMsg = serde_json::from_value(val)?;
                        let _ = pending_tx.send(reply);
                    }
                    SignalMsg::ConnectRequest {
                        target_device_id,
                        invite_code,
                        session_id,
                        candidates,
                        profile,
                    } => {
                        call_edge_fn(
                            http,
                            base_url,
                            anon_key,
                            serde_json::json!({
                                "action": "connect_request",
                                "auth_token": auth_token,
                                "from_device_id": from_device_id,
                                "target_device_id": target_device_id,
                                "invite_code": invite_code,
                                "session_id": session_id,
                                "candidates": candidates,
                                "profile": profile,
                            }),
                        )
                        .await?;
                    }
                    SignalMsg::ConnectAnswer {
                        target_device_id,
                        session_id,
                        accepted,
                        candidates,
                        noise_public_key_b64,
                        profile,
                    } => {
                        let started = std::time::Instant::now();
                        let topic = format!("aether:dev:{target_device_id}");
                        let payload = serde_json::to_value(msg)?;
                        // Fast path: send ConnectAnswer directly to the client's Realtime topic
                        // (0 Edge Function invocations, skips cold-start latency).
                        match broadcast_realtime(
                            http, base_url, anon_key, &topic, "signal", payload,
                        )
                        .await
                        {
                            Ok(()) => {
                                tracing::info!(
                                    "[PERF] ConnectAnswer direct Realtime broadcast ok in {}ms (topic={topic})",
                                    started.elapsed().as_millis()
                                );
                            }
                            Err(e) => {
                                tracing::warn!(
                                    "ConnectAnswer direct broadcast failed ({e}); falling back to signaling-api"
                                );
                                call_edge_fn(
                                    http,
                                    base_url,
                                    anon_key,
                                    serde_json::json!({
                                        "action": "connect_answer",
                                        "auth_token": auth_token,
                                        "from_device_id": from_device_id,
                                        "target_device_id": target_device_id,
                                        "session_id": session_id,
                                        "accepted": accepted,
                                        "candidates": candidates,
                                        "noise_public_key_b64": noise_public_key_b64,
                                        "profile": profile,
                                    }),
                                )
                                .await?;
                            }
                        }
                    }
                    other => {
                        anyhow::bail!("Unsupported outbound SignalMsg for Supabase: {other:?}");
                    }
                }
                Ok(())
            }
        }
    }

    pub async fn ping(&mut self) -> anyhow::Result<()> {
        match &self.inner {
            SenderInner::Legacy(ws_tx) => {
                ws_tx.lock().await.send(WsMsg::Ping(Vec::new())).await?;
            }
            SenderInner::Supabase { ws_tx, session, .. } => {
                let ref_id = session.lock().await.next_ref();
                let hb = serde_json::json!({
                    "topic": "phoenix",
                    "event": "heartbeat",
                    "payload": {},
                    "ref": ref_id,
                });
                ws_tx.lock().await.send(WsMsg::Text(hb.to_string())).await?;
            }
        }
        Ok(())
    }

    pub async fn close(&mut self) {
        match &self.inner {
            SenderInner::Legacy(ws_tx) | SenderInner::Supabase { ws_tx, .. } => {
                let _ = ws_tx.lock().await.send(WsMsg::Close(None)).await;
            }
        }
    }
}

pub struct SignalReceiver {
    inner: ReceiverInner,
}

enum ReceiverInner {
    Legacy {
        ws_rx: WsStream,
        ws_tx: Arc<Mutex<WsSink>>,
    },
    Supabase {
        ws_rx: WsStream,
        ws_tx: Arc<Mutex<WsSink>>,
        session: Arc<Mutex<SupabaseSession>>,
        pending_rx: mpsc::UnboundedReceiver<SignalMsg>,
        buffered: VecDeque<SignalMsg>,
    },
}

impl SignalReceiver {
    pub async fn recv(&mut self) -> anyhow::Result<SignalMsg> {
        loop {
            if let Some(msg) = self.recv_activity().await? {
                return Ok(msg);
            }
        }
    }

    pub async fn recv_activity(&mut self) -> anyhow::Result<Option<SignalMsg>> {
        match &mut self.inner {
            ReceiverInner::Legacy { ws_rx, ws_tx } => {
                while let Some(frame) = ws_rx.next().await {
                    match frame? {
                        WsMsg::Text(txt) => return Ok(Some(serde_json::from_str(&txt)?)),
                        WsMsg::Ping(data) => {
                            let _ = ws_tx.lock().await.send(WsMsg::Pong(data)).await;
                            return Ok(None);
                        }
                        WsMsg::Pong(_) => return Ok(None),
                        WsMsg::Close(_) => break,
                        _ => continue,
                    }
                }
                anyhow::bail!("signaling WebSocket closed")
            }
            ReceiverInner::Supabase {
                ws_rx,
                ws_tx,
                session,
                pending_rx,
                buffered,
            } => {
                if let Some(msg) = buffered.pop_front() {
                    return Ok(Some(msg));
                }
                loop {
                    tokio::select! {
                        maybe_pending = pending_rx.recv() => {
                            if let Some(msg) = maybe_pending {
                                return Ok(Some(msg));
                            }
                        }
                        maybe_frame = ws_rx.next() => {
                            let Some(frame) = maybe_frame else {
                                anyhow::bail!("Supabase Realtime WebSocket closed");
                            };
                            match frame? {
                                WsMsg::Text(txt) => {
                                    let val: serde_json::Value = match serde_json::from_str(&txt) {
                                        Ok(v) => v,
                                        Err(_) => continue,
                                    };
                                    let event = val.get("event").and_then(|v| v.as_str()).unwrap_or("");
                                    match event {
                                        "broadcast" => {
                                            let Some(payload) = val.get("payload").and_then(|p| p.get("payload")) else {
                                                continue;
                                            };
                                            let msg: SignalMsg = match serde_json::from_value(payload.clone()) {
                                                Ok(m) => m,
                                                Err(_) => continue,
                                            };
                                            if let SignalMsg::LoginQrApproved { ref device_token, .. } = msg {
                                                let dev_id = {
                                                    let mut st = session.lock().await;
                                                    st.auth_token = device_token.clone();
                                                    st.device_id.clone()
                                                };
                                                if !dev_id.is_empty() {
                                                    let _ = phx_join(ws_tx, session, &format!("realtime:aether:dev:{dev_id}")).await;
                                                }
                                            }
                                            return Ok(Some(msg));
                                        }
                                        "phx_reply" | "phx_error" | "system" => {
                                            return Ok(None);
                                        }
                                        _ => continue,
                                    }
                                }
                                WsMsg::Ping(data) => {
                                    let _ = ws_tx.lock().await.send(WsMsg::Pong(data)).await;
                                    return Ok(None);
                                }
                                WsMsg::Pong(_) => return Ok(None),
                                WsMsg::Close(_) => {
                                    anyhow::bail!("Supabase Realtime WebSocket closed");
                                }
                                _ => continue,
                            }
                        }
                    }
                }
            }
        }
    }
}

pub struct SignalingClient {
    sender: SignalSender,
    receiver: SignalReceiver,
}

fn ensure_rustls_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

impl SignalingClient {
    pub async fn connect_only(ws_url: &str) -> anyhow::Result<Self> {
        ensure_rustls_provider();
        if let Some((base_url, anon_key)) = parse_supabase_url(ws_url) {
            let rt_url = supabase_realtime_ws_url(&base_url, &anon_key);
            let (ws, _) = connect_async(&rt_url).await?;
            let (ws_tx, ws_rx) = ws.split();
            let ws_tx = Arc::new(Mutex::new(ws_tx));
            let session = Arc::new(Mutex::new(SupabaseSession::default()));
            let (pending_tx, pending_rx) = mpsc::unbounded_channel();
            return Ok(Self {
                sender: SignalSender {
                    inner: SenderInner::Supabase {
                        base_url,
                        anon_key,
                        http: shared_http_client(),
                        session: Arc::clone(&session),
                        ws_tx: Arc::clone(&ws_tx),
                        pending_tx,
                    },
                },
                receiver: SignalReceiver {
                    inner: ReceiverInner::Supabase {
                        ws_rx,
                        ws_tx,
                        session,
                        pending_rx,
                        buffered: VecDeque::new(),
                    },
                },
            });
        }

        let (ws, _) = connect_async(ws_url).await?;
        let (ws_tx, ws_rx) = ws.split();
        let ws_tx = Arc::new(Mutex::new(ws_tx));
        Ok(Self {
            sender: SignalSender {
                inner: SenderInner::Legacy(Arc::clone(&ws_tx)),
            },
            receiver: SignalReceiver {
                inner: ReceiverInner::Legacy { ws_rx, ws_tx },
            },
        })
    }

    pub async fn connect_and_register(
        ws_url: &str,
        google_id_token: &str,
        device_id: &str,
        device_name: &str,
        is_host: bool,
        noise_public_key_b64: &str,
    ) -> anyhow::Result<(Self, String, Vec<DeviceRecord>)> {
        ensure_rustls_provider();
        if let Some((base_url, anon_key)) = parse_supabase_url(ws_url) {
            return tokio::time::timeout(Duration::from_secs(12), async {
                let started = std::time::Instant::now();
                let http = shared_http_client();
                let needs_dev_channel = !device_id.is_empty()
                    && device_id != "aether-android-probe"
                    && device_id != "aether-android-approver";

                let register_fut = call_edge_fn(
                    &http,
                    &base_url,
                    &anon_key,
                    serde_json::json!({
                        "action": "register",
                        "auth_token": google_id_token,
                        "device_id": device_id,
                        "device_name": device_name,
                        "is_host": is_host,
                        "noise_public_key_b64": noise_public_key_b64,
                    }),
                );

                let rt_url = supabase_realtime_ws_url(&base_url, &anon_key);
                let ws_fut = async {
                    let (ws, _) = connect_async(&rt_url).await?;
                    let (ws_tx, mut ws_rx) = ws.split();
                    let ws_tx = Arc::new(Mutex::new(ws_tx));
                    let session = Arc::new(Mutex::new(SupabaseSession {
                        auth_token: google_id_token.to_string(),
                        device_id: device_id.to_string(),
                        ref_counter: 0,
                    }));
                    let mut buffered = VecDeque::new();
                    if needs_dev_channel {
                        let join_ref = phx_join(
                            &ws_tx,
                            &session,
                            &format!("realtime:aether:dev:{device_id}"),
                        )
                        .await?;
                        // Wait briefly for Realtime phx_reply so ConnectAnswer cannot be dropped.
                        wait_phx_join_ok(
                            &mut ws_rx,
                            &join_ref,
                            &mut buffered,
                            Duration::from_millis(800),
                        )
                        .await;
                    }
                    Ok::<_, anyhow::Error>((ws_tx, ws_rx, session, buffered))
                };

                // Run HTTP register and Realtime WS connect+join concurrently (halves setup latency).
                let (val, (ws_tx, ws_rx, session, buffered)) =
                    tokio::try_join!(register_fut, ws_fut)?;
                let reply: SignalMsg = serde_json::from_value(val)?;
                let (user_sub, devices) = match reply {
                    SignalMsg::Registered { user_sub, devices } => (user_sub, devices),
                    SignalMsg::Error { message } => {
                        anyhow::bail!("signaling register error: {message}")
                    }
                    other => anyhow::bail!("unexpected register reply: {other:?}"),
                };
                tracing::info!(
                    "[PERF] Supabase connect_and_register (parallel) elapsed={}ms device={}",
                    started.elapsed().as_millis(),
                    device_id
                );
                let (pending_tx, pending_rx) = mpsc::unbounded_channel();
                let client = Self {
                    sender: SignalSender {
                        inner: SenderInner::Supabase {
                            base_url,
                            anon_key,
                            http,
                            session: Arc::clone(&session),
                            ws_tx: Arc::clone(&ws_tx),
                            pending_tx,
                        },
                    },
                    receiver: SignalReceiver {
                        inner: ReceiverInner::Supabase {
                            ws_rx,
                            ws_tx,
                            session,
                            pending_rx,
                            buffered,
                        },
                    },
                };
                Ok((client, user_sub, devices))
            })
            .await
            .map_err(|_| anyhow::anyhow!("signaling connect_and_register timeout (12s)"))?;
        }

        tokio::time::timeout(std::time::Duration::from_secs(12), async {
            let (ws, _) = connect_async(ws_url).await?;
            let (mut ws_tx, mut ws_rx) = ws.split();

            let reg = SignalMsg::Register {
                google_id_token: google_id_token.to_string(),
                device_id: device_id.to_string(),
                device_name: device_name.to_string(),
                is_host,
                noise_public_key_b64: noise_public_key_b64.to_string(),
            };
            ws_tx
                .send(WsMsg::Text(serde_json::to_string(&reg)?))
                .await?;

            while let Some(frame) = ws_rx.next().await {
                let WsMsg::Text(txt) = frame? else {
                    continue;
                };
                let msg: SignalMsg = serde_json::from_str(&txt)?;
                match msg {
                    SignalMsg::Registered { user_sub, devices } => {
                        let ws_tx = Arc::new(Mutex::new(ws_tx));
                        let client = Self {
                            sender: SignalSender {
                                inner: SenderInner::Legacy(Arc::clone(&ws_tx)),
                            },
                            receiver: SignalReceiver {
                                inner: ReceiverInner::Legacy { ws_rx, ws_tx },
                            },
                        };
                        return Ok((client, user_sub, devices));
                    }
                    SignalMsg::Error { message } => {
                        anyhow::bail!("signaling register error: {message}")
                    }
                    _ => {}
                }
            }
            anyhow::bail!("signaling closed before Registered")
        })
        .await
        .map_err(|_| anyhow::anyhow!("signaling connect_and_register timeout (12s)"))?
    }

    pub async fn send(&mut self, msg: &SignalMsg) -> anyhow::Result<()> {
        self.sender.send(msg).await
    }

    pub async fn ping(&mut self) -> anyhow::Result<()> {
        self.sender.ping().await
    }

    pub async fn recv(&mut self) -> anyhow::Result<SignalMsg> {
        self.receiver.recv().await
    }

    /// Reads the next WebSocket frame, returning `Ok(None)` on `Pong` so callers can detect live connections.
    pub async fn recv_activity(&mut self) -> anyhow::Result<Option<SignalMsg>> {
        self.receiver.recv_activity().await
    }

    pub fn into_split(self) -> (SignalSender, SignalReceiver) {
        (self.sender, self.receiver)
    }
}
