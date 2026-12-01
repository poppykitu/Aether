use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use tokio::net::UdpSocket;

/// Minimal RFC 5389 STUN Binding Request / Response parser so Aether has zero heavy dependencies
/// and can query either public STUN servers or Aether's own GCP signaling/STUN endpoint.
const STUN_BINDING_REQUEST: u16 = 0x0001;
const STUN_BINDING_RESPONSE: u16 = 0x0101;
const STUN_MAGIC_COOKIE: u32 = 0x2112_A442;
const ATTR_XOR_MAPPED_ADDRESS: u16 = 0x0020;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum CandidateKind {
    Host,
    ServerReflexive,
    UpnpMapped,
    Relay,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IceCandidate {
    pub addr: SocketAddr,
    pub kind: CandidateKind,
    pub priority: u32,
}

pub async fn query_stun(
    socket: &UdpSocket,
    stun_server: SocketAddr,
) -> anyhow::Result<SocketAddr> {
    let tx_id: [u8; 12] = rand::random();
    let mut req = [0u8; 20];
    req[0..2].copy_from_slice(&STUN_BINDING_REQUEST.to_be_bytes());
    req[2..4].copy_from_slice(&0u16.to_be_bytes());
    req[4..8].copy_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
    req[8..20].copy_from_slice(&tx_id);

    socket.send_to(&req, stun_server).await?;

    let mut buf = [0u8; 512];
    let (len, _) = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        socket.recv_from(&mut buf),
    )
    .await??;

    parse_stun_binding_response(&buf[..len], &tx_id)
}

pub fn build_stun_binding_response(tx_id: &[u8; 12], peer: SocketAddr) -> Vec<u8> {
    let mut resp = Vec::with_capacity(32);
    resp.extend_from_slice(&STUN_BINDING_RESPONSE.to_be_bytes());
    let attr_len: u16 = match peer {
        SocketAddr::V4(_) => 12,
        SocketAddr::V6(_) => 24,
    };
    resp.extend_from_slice(&attr_len.to_be_bytes());
    resp.extend_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
    resp.extend_from_slice(tx_id);

    resp.extend_from_slice(&ATTR_XOR_MAPPED_ADDRESS.to_be_bytes());
    match peer {
        SocketAddr::V4(v4) => {
            resp.extend_from_slice(&8u16.to_be_bytes());
            resp.push(0);
            resp.push(0x01); // IPv4
            let xport = v4.port() ^ ((STUN_MAGIC_COOKIE >> 16) as u16);
            resp.extend_from_slice(&xport.to_be_bytes());
            let xip = u32::from_be_bytes(v4.ip().octets()) ^ STUN_MAGIC_COOKIE;
            resp.extend_from_slice(&xip.to_be_bytes());
        }
        SocketAddr::V6(v6) => {
            resp.extend_from_slice(&20u16.to_be_bytes());
            resp.push(0);
            resp.push(0x02); // IPv6
            let xport = v6.port() ^ ((STUN_MAGIC_COOKIE >> 16) as u16);
            resp.extend_from_slice(&xport.to_be_bytes());
            let mut mask = [0u8; 16];
            mask[0..4].copy_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
            mask[4..16].copy_from_slice(tx_id);
            let mut octets = v6.ip().octets();
            for i in 0..16 {
                octets[i] ^= mask[i];
            }
            resp.extend_from_slice(&octets);
        }
    }
    resp
}

pub fn parse_stun_binding_response(
    buf: &[u8],
    expected_tx_id: &[u8; 12],
) -> anyhow::Result<SocketAddr> {
    if buf.len() < 20 {
        anyhow::bail!("STUN response too short");
    }
    let msg_type = u16::from_be_bytes([buf[0], buf[1]]);
    if msg_type != STUN_BINDING_RESPONSE {
        anyhow::bail!("unexpected STUN message type: {msg_type:#x}");
    }
    if &buf[8..20] != expected_tx_id {
        anyhow::bail!("STUN transaction ID mismatch");
    }
    let msg_len = u16::from_be_bytes([buf[2], buf[3]]) as usize;
    let mut pos = 20;
    let end = (20 + msg_len).min(buf.len());
    while pos + 4 <= end {
        let attr_type = u16::from_be_bytes([buf[pos], buf[pos + 1]]);
        let attr_len = u16::from_be_bytes([buf[pos + 2], buf[pos + 3]]) as usize;
        pos += 4;
        if pos + attr_len > end {
            break;
        }
        if attr_type == ATTR_XOR_MAPPED_ADDRESS && attr_len >= 8 {
            let family = buf[pos + 1];
            let xport = u16::from_be_bytes([buf[pos + 2], buf[pos + 3]]);
            let port = xport ^ ((STUN_MAGIC_COOKIE >> 16) as u16);
            if family == 0x01 {
                let xip = u32::from_be_bytes([
                    buf[pos + 4],
                    buf[pos + 5],
                    buf[pos + 6],
                    buf[pos + 7],
                ]);
                let ip = std::net::Ipv4Addr::from(xip ^ STUN_MAGIC_COOKIE);
                return Ok(SocketAddr::new(ip.into(), port));
            }
        }
        pos += (attr_len + 3) & !3;
    }
    anyhow::bail!("XOR-MAPPED-ADDRESS not found in STUN response")
}
