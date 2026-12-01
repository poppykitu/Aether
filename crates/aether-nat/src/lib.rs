pub mod mdns;
pub mod stun;
pub mod turn;
pub mod upnp;

use aether_proto::{encode_packet, PacketHeader, PacketType};
use std::net::SocketAddr;
use std::sync::Arc;
use stun::{query_stun, CandidateKind, IceCandidate};
use tokio::net::UdpSocket;
use upnp::{local_lan_ipv4, try_upnp_map};

/// Gathers Host (LAN), UPnP-mapped, and STUN Server-Reflexive candidates on a single bound UDP socket.
pub async fn gather_candidates(
    socket: &UdpSocket,
    stun_servers: &[SocketAddr],
) -> Vec<IceCandidate> {
    let mut candidates = Vec::new();
    let local_port = socket.local_addr().map(|a| a.port()).unwrap_or(0);

    if let Some(lan_ip) = local_lan_ipv4() {
        let lan_addr = SocketAddr::new(lan_ip.into(), local_port);
        candidates.push(IceCandidate {
            addr: lan_addr,
            kind: CandidateKind::Host,
            priority: 100,
        });

        if let Some(upnp_addr) = try_upnp_map(lan_addr, 3600).await {
            candidates.push(IceCandidate {
                addr: upnp_addr,
                kind: CandidateKind::UpnpMapped,
                priority: 90,
            });
        }
    }

    for &stun in stun_servers {
        if let Ok(srflx) = query_stun(socket, stun).await {
            if !candidates.iter().any(|c| c.addr == srflx) {
                candidates.push(IceCandidate {
                    addr: srflx,
                    kind: CandidateKind::ServerReflexive,
                    priority: 80,
                });
            }
            break;
        }
    }

    candidates
}

/// Performs simultaneous UDP hole punching against a remote peer's ICE candidates
/// using Aether's Ping/Pong packets, returning the first reachable peer address.
pub async fn punch_udp_hole(
    socket: Arc<UdpSocket>,
    remote_candidates: &[IceCandidate],
    session_id: u32,
    timeout: std::time::Duration,
) -> anyhow::Result<SocketAddr> {
    let ping = encode_packet(&PacketHeader::new(PacketType::Ping, session_id, 1), b"ICE");
    let deadline = tokio::time::Instant::now() + timeout;
    let mut interval = tokio::time::interval(std::time::Duration::from_millis(120));
    let mut buf = [0u8; 256];

    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => {
                anyhow::bail!("UDP hole punching timed out; TURN relay fallback required");
            }
            _ = interval.tick() => {
                for cand in remote_candidates {
                    let _ = socket.send_to(&ping, cand.addr).await;
                }
            }
            res = socket.recv_from(&mut buf) => {
                if let Ok((len, peer)) = res {
                    if let Ok((hdr, _)) = PacketHeader::decode(&buf[..len]) {
                        if hdr.session_id == session_id {
                            if hdr.packet_type == PacketType::Ping {
                                let pong = encode_packet(&PacketHeader::new(PacketType::Pong, session_id, hdr.sequence), b"ICE");
                                let _ = socket.send_to(&pong, peer).await;
                                return Ok(peer);
                            } else if hdr.packet_type == PacketType::Pong {
                                return Ok(peer);
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stun_response_roundtrip() {
        let tx_id = [7u8; 12];
        let addr: SocketAddr = "203.0.113.42:51820".parse().unwrap();
        let resp = stun::build_stun_binding_response(&tx_id, addr);
        let parsed = stun::parse_stun_binding_response(&resp, &tx_id).unwrap();
        assert_eq!(parsed, addr);
    }

    #[tokio::test]
    async fn loopback_hole_punch_succeeds() {
        let s1 = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let s2 = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let a1 = s1.local_addr().unwrap();
        let a2 = s2.local_addr().unwrap();

        let c1 = vec![IceCandidate { addr: a1, kind: CandidateKind::Host, priority: 100 }];
        let c2 = vec![IceCandidate { addr: a2, kind: CandidateKind::Host, priority: 100 }];

        let (r1, r2) = tokio::join!(
            punch_udp_hole(s1, &c2, 42, std::time::Duration::from_secs(2)),
            punch_udp_hole(s2, &c1, 42, std::time::Duration::from_secs(2)),
        );
        assert_eq!(r1.unwrap(), a2);
        assert_eq!(r2.unwrap(), a1);
    }

    #[test]
    fn lan_beacon_and_turn_defaults() {
        let beacon = mdns::LanBeacon::new("dev-1", "Gaming-PC", 48000);
        let bytes = serde_json::to_vec(&beacon).unwrap();
        let decoded: mdns::LanBeacon = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(decoded, beacon);
        assert_eq!(turn::TurnConfig::default().max_relay_bitrate_kbps, 20_000);
    }
}
