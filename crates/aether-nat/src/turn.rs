use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use tokio::net::UdpSocket;

const TURN_ALLOCATE_REQUEST: u16 = 0x0003;
const STUN_MAGIC_COOKIE: u32 = 0x2112_A442;
const ATTR_REQUESTED_TRANSPORT: u16 = 0x0019;

/// Decoupled TURN relay configuration (kept separate from GCP e2-micro signaling).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TurnConfig {
    pub server_addr: SocketAddr,
    pub username: String,
    pub credential: String,
    /// Optional bitrate cap (kbps) when falling back to metered TURN relay.
    pub max_relay_bitrate_kbps: u32,
}

impl Default for TurnConfig {
    fn default() -> Self {
        Self {
            server_addr: "127.0.0.1:3478".parse().unwrap(),
            username: String::new(),
            credential: String::new(),
            max_relay_bitrate_kbps: 20_000,
        }
    }
}

/// Abstract relay transport used when both peers sit behind Symmetric NAT.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelayAllocation {
    pub relayed_addr: SocketAddr,
    pub turn_server: SocketAddr,
    pub max_bitrate_kbps: u32,
}

/// Builds an RFC 5766 TURN Allocate Request (UDP transport = 17).
pub fn build_turn_allocate_request(tx_id: &[u8; 12]) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(28);
    pkt.extend_from_slice(&TURN_ALLOCATE_REQUEST.to_be_bytes());
    pkt.extend_from_slice(&8u16.to_be_bytes()); // 1 attribute (8 bytes)
    pkt.extend_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
    pkt.extend_from_slice(tx_id);

    // REQUESTED-TRANSPORT: 17 (UDP) + 3 reserved zero bytes
    pkt.extend_from_slice(&ATTR_REQUESTED_TRANSPORT.to_be_bytes());
    pkt.extend_from_slice(&4u16.to_be_bytes());
    pkt.extend_from_slice(&[17u8, 0, 0, 0]);
    pkt
}

/// Sends a TURN Allocate probe to the configured external TURN server.
pub async fn probe_turn_allocate(
    socket: &UdpSocket,
    cfg: &TurnConfig,
) -> anyhow::Result<Vec<u8>> {
    let tx_id: [u8; 12] = rand::random();
    let req = build_turn_allocate_request(&tx_id);
    socket.send_to(&req, cfg.server_addr).await?;

    let mut buf = [0u8; 512];
    let (len, _) = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        socket.recv_from(&mut buf),
    )
    .await??;
    Ok(buf[..len].to_vec())
}
