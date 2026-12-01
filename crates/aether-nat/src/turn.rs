use serde::{Deserialize, Serialize};
use std::net::SocketAddr;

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
