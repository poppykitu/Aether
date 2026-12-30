use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use tokio::net::UdpSocket;

/// Zero-hop LAN discovery multicast group for Aether Hosts & Clients.
/// Uses an Aether-specific multicast group to avoid Windows port-5353 mDNS conflicts.
pub const AETHER_LAN_MCAST_ADDR: Ipv4Addr = Ipv4Addr::new(239, 255, 77, 77);
pub const AETHER_LAN_DISCOVERY_PORT: u16 = 47_777;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LanBeacon {
    pub service: String,
    pub device_id: String,
    pub device_name: String,
    pub stream_port: u16,
}

impl LanBeacon {
    pub fn new(
        device_id: impl Into<String>,
        device_name: impl Into<String>,
        stream_port: u16,
    ) -> Self {
        Self {
            service: "_aether._udp.local".into(),
            device_id: device_id.into(),
            device_name: device_name.into(),
            stream_port,
        }
    }
}

/// Broadcasts an Aether Host beacon onto the local LAN multicast group.
pub async fn send_lan_beacon(beacon: &LanBeacon) -> anyhow::Result<()> {
    let sock = UdpSocket::bind("0.0.0.0:0").await?;
    let payload = serde_json::to_vec(beacon)?;
    let target = SocketAddr::V4(SocketAddrV4::new(
        AETHER_LAN_MCAST_ADDR,
        AETHER_LAN_DISCOVERY_PORT,
    ));
    sock.send_to(&payload, target).await?;
    Ok(())
}

/// Listens for one Aether Host LAN beacon within `timeout`.
pub async fn discover_lan_host(
    timeout: std::time::Duration,
) -> anyhow::Result<(LanBeacon, SocketAddr)> {
    let sock = UdpSocket::bind(SocketAddr::V4(SocketAddrV4::new(
        Ipv4Addr::UNSPECIFIED,
        AETHER_LAN_DISCOVERY_PORT,
    )))
    .await?;
    sock.join_multicast_v4(AETHER_LAN_MCAST_ADDR, Ipv4Addr::UNSPECIFIED)?;

    let mut buf = [0u8; 1024];
    let (len, src) = tokio::time::timeout(timeout, sock.recv_from(&mut buf)).await??;
    let beacon: LanBeacon = serde_json::from_slice(&buf[..len])?;
    if beacon.service != "_aether._udp.local" {
        anyhow::bail!("unexpected service tag: {}", beacon.service);
    }
    let port = beacon.stream_port;
    Ok((beacon, SocketAddr::new(src.ip(), port)))
}
