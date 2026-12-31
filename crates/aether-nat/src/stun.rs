use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;

/// TTL for cached secondary STUN DNS resolutions so repeat connects avoid DNS stalls.
const STUN_DNS_CACHE_TTL: Duration = Duration::from_secs(300);

type StunDnsCacheEntry = (Instant, Vec<SocketAddr>);
static STUN_DNS_CACHE: OnceLock<Mutex<Option<StunDnsCacheEntry>>> = OnceLock::new();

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

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum NatType {
    Cone,
    Symmetric,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerNetworkProfile {
    pub lan_candidates: Vec<IceCandidate>,
    pub public_ip: Option<std::net::IpAddr>,
    pub port_1: Option<u16>,
    pub port_2: Option<u16>,
    pub delta: i32,
    pub nat_type: NatType,
    pub candidates: Vec<IceCandidate>,
}

impl PeerNetworkProfile {
    pub fn from_candidates(candidates: Vec<IceCandidate>) -> Self {
        let lan_candidates: Vec<IceCandidate> = candidates
            .iter()
            .filter(|c| c.kind == CandidateKind::Host)
            .cloned()
            .collect();
        let srflx: Vec<&IceCandidate> = candidates
            .iter()
            .filter(|c| c.kind == CandidateKind::ServerReflexive)
            .collect();
        let (public_ip, port_1, port_2, delta, nat_type) = match srflx.len() {
            n if n >= 2 => {
                let first = srflx[0];
                let last = srflx[n - 1];
                let prev = srflx[n - 2];
                let all_same = srflx.iter().all(|c| c.addr == first.addr);
                if all_same {
                    (
                        Some(first.addr.ip()),
                        Some(first.addr.port()),
                        Some(last.addr.port()),
                        0,
                        NatType::Cone,
                    )
                } else {
                    let p_prev = prev.addr.port();
                    let p_last = last.addr.port();
                    let raw_delta = p_last as i32 - p_prev as i32;
                    // When 3+ STUN responses arrive, prefer the step between two responses
                    // with the smallest non-zero magnitude (filters out concurrent background noise).
                    let mut best_delta = raw_delta;
                    if n >= 3 {
                        let d1 = srflx[1].addr.port() as i32 - srflx[0].addr.port() as i32;
                        let d2 = srflx[2].addr.port() as i32 - srflx[1].addr.port() as i32;
                        if d1 != 0 && d2 != 0 && d1.signum() == d2.signum() {
                            best_delta = if d1.abs() <= d2.abs() { d1 } else { d2 };
                        } else if d1 != 0 && d1.abs() <= 64 {
                            best_delta = d1;
                        } else if d2 != 0 && d2.abs() <= 64 {
                            best_delta = d2;
                        }
                    }
                    let same_ip = srflx.iter().all(|c| c.addr.ip() == last.addr.ip());
                    let ip = if same_ip {
                        last.addr.ip()
                    } else {
                        first.addr.ip()
                    };
                    (
                        Some(ip),
                        Some(p_prev),
                        Some(p_last),
                        best_delta,
                        NatType::Symmetric,
                    )
                }
            }
            1 => {
                let c1 = srflx[0];
                (
                    Some(c1.addr.ip()),
                    Some(c1.addr.port()),
                    None,
                    0,
                    NatType::Unknown,
                )
            }
            _ => (None, None, None, 0, NatType::Unknown),
        };
        Self {
            lan_candidates,
            public_ip,
            port_1,
            port_2,
            delta,
            nat_type,
            candidates,
        }
    }
}

/// Resolves a secondary public STUN server (Google / Cloudflare) in addition to `primary`
/// so Phase 1 can perform Multi-STUN NAT profiling (Cone vs Symmetric + Delta).
/// When `AETHER_SECONDARY_STUN` is set (comma-separated `ip:port` or `host:port`), uses those
/// instead of public internet STUN servers for isolated NAT lab testing.
pub async fn default_stun_servers(primary: SocketAddr) -> Vec<SocketAddr> {
    let mut servers = vec![primary];
    if let Ok(sec) = std::env::var("AETHER_SECONDARY_STUN") {
        for entry in sec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if let Ok(addr) = entry.parse::<SocketAddr>() {
                if !servers.contains(&addr) {
                    servers.push(addr);
                }
            } else if let Ok(Ok(addrs)) = tokio::time::timeout(
                std::time::Duration::from_millis(900),
                tokio::net::lookup_host(entry),
            )
            .await
            {
                for addr in addrs {
                    if addr.is_ipv4() && !servers.contains(&addr) {
                        servers.push(addr);
                        break;
                    }
                }
            }
        }
        if servers.len() >= 2 {
            return servers;
        }
    }
    let cache = STUN_DNS_CACHE.get_or_init(|| Mutex::new(None));
    let cached_secondaries = cache.lock().ok().and_then(|g| {
        g.as_ref()
            .and_then(|(ts, addrs)| (ts.elapsed() < STUN_DNS_CACHE_TTL).then(|| addrs.clone()))
    });

    let resolved_secondaries = if let Some(addrs) = cached_secondaries {
        addrs
    } else {
        let mut found = Vec::new();
        let (google_res, cf_res) = tokio::join!(
            tokio::time::timeout(
                Duration::from_millis(250),
                tokio::net::lookup_host("stun.l.google.com:19302"),
            ),
            tokio::time::timeout(
                Duration::from_millis(250),
                tokio::net::lookup_host("stun.cloudflare.com:3478"),
            ),
        );
        for res in [google_res, cf_res] {
            if let Ok(Ok(addrs)) = res {
                for addr in addrs {
                    if addr.is_ipv4() && !found.contains(&addr) {
                        found.push(addr);
                        break;
                    }
                }
            }
        }
        if found.len() < 2 {
            // Fallback well-known IPv4 STUN endpoints if DNS is slow or unavailable
            for fallback in ["74.125.250.129:19302", "162.159.207.0:3478"] {
                if let Ok(addr) = fallback.parse::<SocketAddr>() {
                    if !found.contains(&addr) {
                        found.push(addr);
                    }
                }
            }
        }
        if !found.is_empty() {
            if let Ok(mut g) = cache.lock() {
                *g = Some((Instant::now(), found.clone()));
            }
        }
        found
    };

    for addr in resolved_secondaries {
        if addr.ip() != primary.ip() && !servers.contains(&addr) {
            servers.push(addr);
            if servers.len() >= 3 {
                return servers;
            }
        }
    }
    servers
}

/// Returns true if `buf` looks like an RFC 5389 STUN Binding Response.
pub fn is_stun_binding_response(buf: &[u8]) -> bool {
    buf.len() >= 20
        && u16::from_be_bytes([buf[0], buf[1]]) == STUN_BINDING_RESPONSE
        && u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]) == STUN_MAGIC_COOKIE
}

/// Sends concurrent RFC 5389 STUN Binding Requests on the same bound UDP socket
/// to multiple distinct STUN servers and returns `(stun_server, mapped_addr)` pairs.
pub async fn query_stun_multi(
    socket: &UdpSocket,
    stun_servers: &[SocketAddr],
) -> Vec<(SocketAddr, SocketAddr)> {
    query_stun_multi_with_rx(socket, stun_servers, None).await
}

/// Same as `query_stun_multi`, but can also consume STUN Binding Responses forwarded
/// from an external socket reader loop via `ext_rx` to avoid `recv_from` races.
pub async fn query_stun_multi_with_rx(
    socket: &UdpSocket,
    stun_servers: &[SocketAddr],
    mut ext_rx: Option<&mut tokio::sync::broadcast::Receiver<Vec<u8>>>,
) -> Vec<(SocketAddr, SocketAddr)> {
    let started = std::time::Instant::now();
    tracing::info!(
        "[STUN] Querying {} servers: {:?}",
        stun_servers.len(),
        stun_servers
    );
    let mut pending: Vec<(SocketAddr, [u8; 12])> = Vec::with_capacity(stun_servers.len());
    for &srv in stun_servers {
        let tx_id: [u8; 12] = rand::random();
        let mut req = [0u8; 20];
        req[0..2].copy_from_slice(&STUN_BINDING_REQUEST.to_be_bytes());
        req[2..4].copy_from_slice(&0u16.to_be_bytes());
        req[4..8].copy_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
        req[8..20].copy_from_slice(&tx_id);
        match socket.send_to(&req, srv).await {
            Ok(_) => pending.push((srv, tx_id)),
            Err(e) => tracing::warn!("[STUN] send_to {srv} failed: {e}"),
        }
    }

    let mut results: Vec<(usize, SocketAddr, SocketAddr)> = Vec::new();
    if pending.is_empty() {
        return Vec::new();
    }

    let mut deadline = tokio::time::Instant::now() + Duration::from_millis(550);
    let mut buf = [0u8; 512];
    while results.len() < pending.len() {
        let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
        if rem.is_zero() {
            break;
        }
        let pkt_bytes: Option<Vec<u8>> = if let Some(rx) = ext_rx.as_deref_mut() {
            match tokio::time::timeout(rem, rx.recv()).await {
                Ok(Ok(b)) => Some(b),
                _ => break,
            }
        } else {
            match tokio::time::timeout(rem, socket.recv_from(&mut buf)).await {
                Ok(Ok((len, _))) => Some(buf[..len].to_vec()),
                _ => break,
            }
        };
        if let Some(pkt) = pkt_bytes {
            for (send_idx, (srv, tx_id)) in pending.iter().enumerate() {
                if results.iter().any(|(i, _, _)| *i == send_idx) {
                    continue;
                }
                if let Ok(mapped) = parse_stun_binding_response(&pkt, tx_id) {
                    tracing::info!(
                        "[STUN] {} (idx={}) -> XOR-MAPPED-ADDRESS {} ({}ms)",
                        srv,
                        send_idx,
                        mapped,
                        started.elapsed().as_millis()
                    );
                    results.push((send_idx, *srv, mapped));
                    // Once 2 servers reply (enough to classify Cone vs Symmetric + delta),
                    // cap the remaining wait to 50ms so a slow 3rd server never stalls connect.
                    if results.len() == 2 {
                        let early_cap = tokio::time::Instant::now() + Duration::from_millis(50);
                        if early_cap < deadline {
                            deadline = early_cap;
                        }
                    }
                    break;
                }
            }
        }
    }
    if results.len() < pending.len() {
        tracing::warn!(
            "[STUN] Partial response: {}/{} servers replied within {}ms",
            results.len(),
            pending.len(),
            started.elapsed().as_millis()
        );
    }
    // Preserve request send order so Symmetric NAT delta (port_2 - port_1) keeps the true sign.
    results.sort_by_key(|(send_idx, _, _)| *send_idx);
    results
        .into_iter()
        .map(|(_, srv, mapped)| (srv, mapped))
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IceCandidate {
    pub addr: SocketAddr,
    pub kind: CandidateKind,
    pub priority: u32,
}

pub async fn query_stun(socket: &UdpSocket, stun_server: SocketAddr) -> anyhow::Result<SocketAddr> {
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
                let xip =
                    u32::from_be_bytes([buf[pos + 4], buf[pos + 5], buf[pos + 6], buf[pos + 7]]);
                let ip = std::net::Ipv4Addr::from(xip ^ STUN_MAGIC_COOKIE);
                return Ok(SocketAddr::new(ip.into(), port));
            }
        }
        pos += (attr_len + 3) & !3;
    }
    anyhow::bail!("XOR-MAPPED-ADDRESS not found in STUN response")
}
