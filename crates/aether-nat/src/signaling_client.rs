use crate::stun::{IceCandidate, PeerNetworkProfile};
use aether_proto::ClientPermissions;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio_tungstenite::{connect_async, tungstenite::Message as WsMsg};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceRecord {
    pub device_id: String,
    pub device_name: String,
    pub owner_sub: String,
    pub is_host: bool,
    pub noise_public_key_b64: String,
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

pub struct SignalingClient {
    ws_tx: futures_util::stream::SplitSink<
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
        WsMsg,
    >,
    ws_rx: futures_util::stream::SplitStream<
        tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
    >,
}

impl SignalingClient {
    pub async fn connect_only(ws_url: &str) -> anyhow::Result<Self> {
        let (ws, _) = connect_async(ws_url).await?;
        let (ws_tx, ws_rx) = ws.split();
        Ok(Self { ws_tx, ws_rx })
    }

    pub async fn connect_and_register(
        ws_url: &str,
        google_id_token: &str,
        device_id: &str,
        device_name: &str,
        is_host: bool,
        noise_public_key_b64: &str,
    ) -> anyhow::Result<(Self, String, Vec<DeviceRecord>)> {
        let (ws, _) = connect_async(ws_url).await?;
        let (mut ws_tx, mut ws_rx) = ws.split();

        let reg = SignalMsg::Register {
            google_id_token: google_id_token.to_string(),
            device_id: device_id.to_string(),
            device_name: device_name.to_string(),
            is_host,
            noise_public_key_b64: noise_public_key_b64.to_string(),
        };
        ws_tx.send(WsMsg::Text(serde_json::to_string(&reg)?.into())).await?;

        while let Some(Ok(WsMsg::Text(txt))) = ws_rx.next().await {
            let msg: SignalMsg = serde_json::from_str(&txt)?;
            match msg {
                SignalMsg::Registered { user_sub, devices } => {
                    return Ok((Self { ws_tx, ws_rx }, user_sub, devices));
                }
                SignalMsg::Error { message } => anyhow::bail!("signaling register error: {message}"),
                _ => {}
            }
        }
        anyhow::bail!("signaling closed before Registered")
    }

    pub async fn send(&mut self, msg: &SignalMsg) -> anyhow::Result<()> {
        self.ws_tx
            .send(WsMsg::Text(serde_json::to_string(msg)?.into()))
            .await?;
        Ok(())
    }

    pub async fn recv(&mut self) -> anyhow::Result<SignalMsg> {
        while let Some(Ok(WsMsg::Text(txt))) = self.ws_rx.next().await {
            return Ok(serde_json::from_str(&txt)?);
        }
        anyhow::bail!("signaling WebSocket closed")
    }

    pub fn into_parts(
        self,
    ) -> (
        futures_util::stream::SplitSink<
            tokio_tungstenite::WebSocketStream<
                tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
            >,
            WsMsg,
        >,
        futures_util::stream::SplitStream<
            tokio_tungstenite::WebSocketStream<
                tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
            >,
        >,
    ) {
        (self.ws_tx, self.ws_rx)
    }
}
