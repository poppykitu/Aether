pub mod mdns;
pub mod signaling_client;
pub mod stun;
pub mod turn;
pub mod upnp;

use aether_proto::{encode_packet, PacketHeader, PacketType};
use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;
use stun::{
    default_stun_servers, query_stun, query_stun_multi_with_rx, CandidateKind, IceCandidate,
    NatType, PeerNetworkProfile,
};
use tokio::net::UdpSocket;
use upnp::{is_warp_exit_ipv4, is_warp_tunnel_ipv4, local_lan_ipv4, local_lan_ipv4s, try_upnp_map};

/// Strict maximum UDP payload size (bytes) to avoid IP fragmentation across PPPoE/CGNAT links.
pub const MAX_UDP_PAYLOAD_BYTES: usize = 1300;
/// Idle NAT keep-alive interval (1-byte heartbeat) to prevent CGNAT state table expiration.
pub const NAT_KEEPALIVE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(15);

/// Resolves a STUN address string (either `ip:port` or `hostname:port` like `stun.l.google.com:19302`)
/// into a `SocketAddr`, preferring IPv4 for `0.0.0.0` UDP sockets.
pub async fn resolve_stun_addr(addr: &str) -> anyhow::Result<SocketAddr> {
    let trimmed = addr.trim();
    if let Ok(sock) = trimmed.parse::<SocketAddr>() {
        return Ok(sock);
    }
    let resolved = tokio::net::lookup_host(trimmed).await?;
    let mut fallback = None;
    for candidate in resolved {
        if candidate.is_ipv4() {
            return Ok(candidate);
        }
        if fallback.is_none() {
            fallback = Some(candidate);
        }
    }
    fallback.ok_or_else(|| anyhow::anyhow!("cannot resolve STUN address: {trimmed}"))
}

/// Phase 4: Tunes the persistent UDP socket for ultra-low-latency streaming:
/// - Sets IP_TOS = 0x10 (IPTOS_LOWDELAY) for QoS priority.
/// - Configures send/receive kernel buffers to avoid drops without excessive bufferbloat.
pub fn tune_low_latency_udp_socket(
    std_sock: &std::net::UdpSocket,
    send_buf_bytes: usize,
    recv_buf_bytes: usize,
) {
    let sock_ref = socket2::SockRef::from(std_sock);
    let _ = sock_ref.set_tos_v4(0x10);
    let _ = sock_ref.set_send_buffer_size(send_buf_bytes);
    let _ = sock_ref.set_recv_buffer_size(recv_buf_bytes);
}

/// Tunes a Tokio `UdpSocket` in place for low-latency streaming (IP_TOS + kernel buffer sizes).
pub fn tune_tokio_udp_socket(socket: &UdpSocket, send_buf_bytes: usize, recv_buf_bytes: usize) {
    let sock_ref = socket2::SockRef::from(socket);
    let _ = sock_ref.set_tos_v4(0x10);
    let _ = sock_ref.set_send_buffer_size(send_buf_bytes);
    let _ = sock_ref.set_recv_buffer_size(recv_buf_bytes);
}

/// Attempts a background UPnP port mapping for `socket`'s local port without blocking connection setup.
pub async fn warm_upnp_mapping(socket: &UdpSocket, lease_seconds: u32) -> Option<SocketAddr> {
    let local_port = socket.local_addr().ok()?.port();
    let lan_ip = local_lan_ipv4()?;
    let lan_addr = SocketAddr::new(lan_ip.into(), local_port);
    tokio::time::timeout(
        std::time::Duration::from_millis(800),
        try_upnp_map(lan_addr, lease_seconds),
    )
    .await
    .ok()
    .flatten()
}

/// Phase 1: Gathers Host (LAN), UPnP-mapped, and Multi-STUN Server-Reflexive candidates
/// on a single persistent UDP socket and classifies the peer's NAT profile (Cone vs Symmetric + Delta).
pub async fn profile_nat(socket: &UdpSocket, primary_stun: SocketAddr) -> PeerNetworkProfile {
    profile_nat_with_rx(socket, primary_stun, None).await
}

/// Same as `profile_nat`, but receives STUN Binding Responses via `ext_rx` when another
/// task owns `socket.recv_from`.
pub async fn profile_nat_with_rx(
    socket: &UdpSocket,
    primary_stun: SocketAddr,
    ext_rx: Option<&mut tokio::sync::broadcast::Receiver<Vec<u8>>>,
) -> PeerNetworkProfile {
    let started = std::time::Instant::now();
    let mut candidates = Vec::new();
    let local_port = socket.local_addr().map(|a| a.port()).unwrap_or(0);

    let upnp_fut = async {
        if let Some(lan_ip) = local_lan_ipv4() {
            let lan_addr = SocketAddr::new(lan_ip.into(), local_port);
            if let Ok(Some(upnp_addr)) = tokio::time::timeout(
                std::time::Duration::from_millis(350),
                try_upnp_map(lan_addr, 3600),
            )
            .await
            {
                return Some(upnp_addr);
            }
        }
        None
    };

    let lan_ips = local_lan_ipv4s();
    for lan_ip in &lan_ips {
        let lan_addr = SocketAddr::new((*lan_ip).into(), local_port);
        candidates.push(IceCandidate {
            addr: lan_addr,
            kind: CandidateKind::Host,
            priority: 100,
        });
    }

    let stun_fut = async {
        let servers = default_stun_servers(primary_stun).await;
        query_stun_multi_with_rx(socket, &servers, ext_rx).await
    };

    // Race UPnP alongside STUN, and once STUN finishes only wait up to 40ms grace for UPnP
    // so non-UPnP routers / 4G networks never stall connect setup by hundreds of milliseconds.
    tokio::pin!(upnp_fut);
    tokio::pin!(stun_fut);
    let mut upnp_res = None;
    let mut upnp_done = false;
    let mapped = loop {
        tokio::select! {
            u = &mut upnp_fut, if !upnp_done => {
                upnp_res = u;
                upnp_done = true;
            }
            m = &mut stun_fut => {
                if !upnp_done {
                    if let Ok(u) = tokio::time::timeout(
                        std::time::Duration::from_millis(40),
                        &mut upnp_fut,
                    ).await {
                        upnp_res = u;
                    }
                }
                break m;
            }
        }
    };

    let has_upnp = upnp_res.is_some();
    if let Some(upnp_addr) = upnp_res {
        candidates.push(IceCandidate {
            addr: upnp_addr,
            kind: CandidateKind::UpnpMapped,
            priority: 90,
        });
    }
    let srflx_count = mapped.len();
    for (_, srflx) in mapped {
        candidates.push(IceCandidate {
            addr: srflx,
            kind: CandidateKind::ServerReflexive,
            priority: 80,
        });
    }

    let profile = PeerNetworkProfile::from_candidates(candidates);
    tracing::info!(
        "[PERF] profile_nat elapsed={}ms nat={:?} delta={} srflx={} upnp={}",
        started.elapsed().as_millis(),
        profile.nat_type,
        profile.delta,
        srflx_count,
        has_upnp
    );
    profile
}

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

        if let Ok(Some(upnp_addr)) = tokio::time::timeout(
            std::time::Duration::from_millis(1200),
            try_upnp_map(lan_addr, 3600),
        )
        .await
        {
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

fn is_private_ipv4(ip: &std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => v4.is_private() || v4.is_loopback(),
        std::net::IpAddr::V6(_) => false,
    }
}

fn same_ipv4_slash24(a: &std::net::IpAddr, b: &std::net::IpAddr) -> bool {
    match (a, b) {
        (std::net::IpAddr::V4(va), std::net::IpAddr::V4(vb)) => {
            let oa = va.octets();
            let ob = vb.octets();
            (va.is_private()
                && vb.is_private()
                && oa[0] == ob[0]
                && oa[1] == ob[1]
                && oa[2] == ob[2])
                || (va.is_loopback() && vb.is_loopback())
        }
        _ => false,
    }
}

fn is_warp_host_ip(ip: &std::net::IpAddr) -> bool {
    matches!(ip, std::net::IpAddr::V4(v4) if is_warp_tunnel_ipv4(*v4))
}

fn is_warp_public_ip(ip: &std::net::IpAddr) -> bool {
    matches!(ip, std::net::IpAddr::V4(v4) if is_warp_exit_ipv4(*v4))
}

/// Returns `true` when both peers appear to be on the same LAN (matching non-WARP private `/24`
/// subnet or matching non-WARP public IPv4 behind the same router).
pub fn is_same_lan(local: &PeerNetworkProfile, remote: &PeerNetworkProfile) -> bool {
    let any_warp_tunnel = local
        .candidates
        .iter()
        .chain(remote.candidates.iter())
        .any(|c| is_warp_host_ip(&c.addr.ip()));
    if let (Some(lp), Some(rp)) = (local.public_ip, remote.public_ip) {
        if lp == rp && !is_warp_public_ip(&lp) && !any_warp_tunnel {
            return true;
        }
    }
    for lc in &local.candidates {
        if is_warp_host_ip(&lc.addr.ip()) {
            continue;
        }
        for rc in &remote.candidates {
            if is_warp_host_ip(&rc.addr.ip()) {
                continue;
            }
            if same_ipv4_slash24(&lc.addr.ip(), &rc.addr.ip()) {
                return true;
            }
        }
    }
    false
}

/// Phase 3: Builds adaptive UDP hole-punching target endpoints from local and remote NAT profiles:
/// - Detects same-LAN peers first: prioritizes private IPv4 candidates and skips random port spray.
/// - For Cone-to-Symmetric (4G/CGNAT): predicts `Port_2 + k * Delta` plus a targeted Birthday Paradox window.
/// - For Symmetric-to-Symmetric: applies Birthday Paradox port spray around `Port_2 + Delta`.
pub fn build_adaptive_targets(
    local: &PeerNetworkProfile,
    remote: &PeerNetworkProfile,
) -> Vec<SocketAddr> {
    let mut targets = Vec::new();
    let mut seen = HashSet::new();
    let mut push_unique = |addr: SocketAddr| {
        if seen.insert(addr) {
            targets.push(addr);
        }
    };

    let same_lan = is_same_lan(local, remote);

    // Always prioritize private/LAN candidates first so Wi-Fi/LAN connects in <50ms
    for c in &remote.candidates {
        if is_private_ipv4(&c.addr.ip()) {
            push_unique(c.addr);
        }
    }
    for c in &remote.candidates {
        if !is_private_ipv4(&c.addr.ip()) {
            push_unique(c.addr);
        }
    }

    if same_lan {
        return targets;
    }

    if let Some(pub_ip) = remote.public_ip {
        let base_port = remote.port_2.or(remote.port_1).unwrap_or(0);
        if base_port > 0 {
            let needs_prediction =
                remote.nat_type == NatType::Symmetric || local.nat_type == NatType::Symmetric;
            if needs_prediction {
                let is_sequential = remote.delta != 0 && remote.delta.abs() <= 128;
                let delta = if is_sequential { remote.delta } else { 1 };
                // 1) Linear predicted ports first so sequential Symmetric NATs punch on tick 0 (<1 RTT).
                for k in 1..=32i32 {
                    let p = (base_port as i32) + k * delta;
                    if (1024..=65535).contains(&p) {
                        push_unique(SocketAddr::new(pub_ip, p as u16));
                    }
                }
                // 2) Reverse / unit-step fallback in case a concurrent UDP packet shifted port_2.
                for k in 1..=8i32 {
                    let p = (base_port as i32) - k * delta;
                    if (1024..=65535).contains(&p) {
                        push_unique(SocketAddr::new(pub_ip, p as u16));
                    }
                }
                if delta.abs() != 1 {
                    for offset in 1..=16i32 {
                        for p in [(base_port as i32) + offset, (base_port as i32) - offset] {
                            if (1024..=65535).contains(&p) {
                                push_unique(SocketAddr::new(pub_ip, p as u16));
                            }
                        }
                    }
                }
                // 3) Birthday Paradox spray: ~180 ports centered around predicted next port,
                // PLUS 2,500 uniformly random ports across 1024..=65535 for random-allocating CGNATs (e.g., 4G).
                let center = ((base_port as i32) + delta).clamp(1024, 65535);
                for offset in 1..=90i32 {
                    for p in [center + offset, center - offset] {
                        if (1024..=65535).contains(&p) {
                            push_unique(SocketAddr::new(pub_ip, p as u16));
                        }
                    }
                }
                for _ in 0..2500 {
                    let p: u16 = rand::random::<u16>().max(1024);
                    push_unique(SocketAddr::new(pub_ip, p));
                }
            } else if remote.nat_type == NatType::Unknown {
                // Only 1 STUN server replied: add a lightweight ±16 probe so sequential Symmetric
                // NATs behind a partially blocked STUN path still punch rapidly.
                for offset in 1..=16i32 {
                    for p in [(base_port as i32) + offset, (base_port as i32) - offset] {
                        if (1024..=65535).contains(&p) {
                            push_unique(SocketAddr::new(pub_ip, p as u16));
                        }
                    }
                }
            }
        }
    }
    targets
}

/// Phase 3 (Birthday Paradox Multi-Socket): When local peer is behind random-port Symmetric CGNAT,
/// opens up to 96 ephemeral UDP sockets probing the remote peer's endpoints so the remote
/// peer's 2,500-port spray achieves >97.5% Birthday Paradox collision probability per cycle.
/// Also probes predicted sequential ports when both peers are Symmetric.
/// Returns the exact winning `(punched_socket, remote_addr)` and drops all other sockets.
pub async fn punch_udp_hole_adaptive_multi(
    primary_socket: Arc<UdpSocket>,
    local: &PeerNetworkProfile,
    remote: &PeerNetworkProfile,
    session_id: u32,
    timeout: std::time::Duration,
) -> anyhow::Result<(Arc<UdpSocket>, SocketAddr)> {
    if local.nat_type != NatType::Symmetric || is_same_lan(local, remote) {
        let peer = punch_udp_hole_adaptive(
            Arc::clone(&primary_socket),
            local,
            remote,
            session_id,
            timeout,
        )
        .await?;
        return Ok((primary_socket, peer));
    }

    const MULTI_SOCKET_COUNT: usize = 96;
    const PROBE_SOCK_BUF: usize = 64 * 1024;
    let mut sockets = Vec::with_capacity(MULTI_SOCKET_COUNT);
    sockets.push(Arc::clone(&primary_socket));
    for _ in 1..MULTI_SOCKET_COUNT {
        if let Ok(std_s) = std::net::UdpSocket::bind("0.0.0.0:0") {
            if std_s.set_nonblocking(true).is_ok() {
                // Keep probe socket buffers small; tune the winning socket after punch succeeds.
                let sock_ref = socket2::SockRef::from(&std_s);
                let _ = sock_ref.set_tos_v4(0x10);
                let _ = sock_ref.set_send_buffer_size(PROBE_SOCK_BUF);
                let _ = sock_ref.set_recv_buffer_size(PROBE_SOCK_BUF);
                if let Ok(s) = UdpSocket::from_std(std_s) {
                    sockets.push(Arc::new(s));
                }
            }
        }
    }

    let started = std::time::Instant::now();
    let ping = encode_packet(&PacketHeader::new(PacketType::Ping, session_id, 1), b"ICE");
    let mut primary_targets: Vec<SocketAddr> = Vec::new();
    let mut seen_primary = HashSet::new();
    for c in &remote.candidates {
        if is_private_ipv4(&c.addr.ip()) && seen_primary.insert(c.addr) {
            primary_targets.push(c.addr);
        }
    }
    for c in &remote.candidates {
        if !is_private_ipv4(&c.addr.ip()) && seen_primary.insert(c.addr) {
            primary_targets.push(c.addr);
        }
    }
    if primary_targets.is_empty() {
        anyhow::bail!("no remote P2P candidates available");
    }

    // For Symmetric-to-Symmetric, also distribute predicted sequential ports across probe sockets
    // instead of only hitting the stale STUN ports.
    let sym_to_sym_predicted: Vec<SocketAddr> = if remote.nat_type == NatType::Symmetric {
        build_adaptive_targets(local, remote)
            .into_iter()
            .filter(|a| !seen_primary.contains(a))
            .take(256)
            .collect()
    } else {
        Vec::new()
    };

    tracing::info!(
        "[ICE-MULTI] session={} local_nat={:?} remote_nat={:?} sockets={} primary_targets={} predicted={}",
        session_id,
        local.nat_type,
        remote.nat_type,
        sockets.len(),
        primary_targets.len(),
        sym_to_sym_predicted.len()
    );

    let (tx, mut rx) = tokio::sync::mpsc::channel::<(usize, SocketAddr, PacketType, u32)>(32);
    let mut handles = Vec::with_capacity(sockets.len());

    for (idx, sock) in sockets.iter().enumerate() {
        let sock = Arc::clone(sock);
        let tx = tx.clone();
        let ping = ping.clone();
        let mut targets = primary_targets.clone();
        if !sym_to_sym_predicted.is_empty() {
            // Each socket covers a couple of predicted remote ports in addition to primary targets.
            for k in 0..3 {
                let p_idx = (idx * 3 + k) % sym_to_sym_predicted.len();
                let addr = sym_to_sym_predicted[p_idx];
                if !targets.contains(&addr) {
                    targets.push(addr);
                }
            }
        }
        handles.push(tokio::spawn(async move {
            let mut buf = [0u8; 256];
            let mut retry_num = 0u32;
            loop {
                for &addr in &targets {
                    let _ = sock.send_to(&ping, addr).await;
                }
                let wait = if retry_num < 10 {
                    std::time::Duration::from_millis(50)
                } else {
                    std::time::Duration::from_millis(100)
                };
                retry_num = retry_num.saturating_add(1);
                let deadline = tokio::time::Instant::now() + wait;
                loop {
                    let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
                    if rem.is_zero() {
                        break;
                    }
                    match tokio::time::timeout(rem, sock.recv_from(&mut buf)).await {
                        Ok(Ok((len, peer))) => {
                            if let Ok((hdr, _)) = PacketHeader::decode(&buf[..len]) {
                                if hdr.session_id == session_id
                                    && (hdr.packet_type == PacketType::Ping
                                        || hdr.packet_type == PacketType::Pong)
                                {
                                    let _ =
                                        tx.send((idx, peer, hdr.packet_type, hdr.sequence)).await;
                                    return;
                                }
                            }
                        }
                        Ok(Err(_)) => break,
                        Err(_) => break,
                    }
                }
            }
        }));
    }
    drop(tx);

    let res = tokio::time::timeout(timeout, rx.recv()).await;
    for h in handles {
        h.abort();
    }

    match res {
        Ok(Some((idx, peer, pkt_type, seq))) => {
            let winning_sock = Arc::clone(&sockets[idx]);
            if idx != 0 {
                tune_tokio_udp_socket(&winning_sock, 1024 * 1024, 2 * 1024 * 1024);
            }
            tracing::info!(
                "[ICE-MULTI] PUNCH_OK sock_idx={} local={:?} peer={} pkt={:?} seq={} elapsed_ms={}",
                idx,
                winning_sock.local_addr().ok(),
                peer,
                pkt_type,
                seq,
                started.elapsed().as_millis()
            );
            if pkt_type == PacketType::Ping {
                let pong = encode_packet(
                    &PacketHeader::new(PacketType::Pong, session_id, seq),
                    b"ICE",
                );
                let _ = winning_sock.send_to(&pong, peer).await;
            }
            Ok((winning_sock, peer))
        }
        _ => {
            tracing::warn!(
                "[ICE-MULTI] PUNCH_TIMEOUT after {}ms (local={:?}, remote={:?})",
                started.elapsed().as_millis(),
                local.nat_type,
                remote.nat_type
            );
            anyhow::bail!(
                "True P2P UDP hole punching timed out (local={:?}, remote={:?}; zero-relay mode)",
                local.nat_type,
                remote.nat_type
            )
        }
    }
}

/// Phase 3: Performs adaptive simultaneous UDP hole punching on the single persistent socket,
/// locking onto the exact remote endpoint upon receiving a valid Ping/Pong with `session_id`.
pub async fn punch_udp_hole_adaptive(
    socket: Arc<UdpSocket>,
    local: &PeerNetworkProfile,
    remote: &PeerNetworkProfile,
    session_id: u32,
    timeout: std::time::Duration,
) -> anyhow::Result<SocketAddr> {
    let started = std::time::Instant::now();
    let targets = build_adaptive_targets(local, remote);
    if targets.is_empty() {
        anyhow::bail!("no remote P2P candidates available");
    }
    tracing::info!(
        "[ICE-ADAPTIVE] session={} local_nat={:?} remote_nat={:?} targets={} primary_cands={}",
        session_id,
        local.nat_type,
        remote.nat_type,
        targets.len(),
        remote.candidates.len()
    );

    let ping = encode_packet(&PacketHeader::new(PacketType::Ping, session_id, 1), b"ICE");
    let deadline = tokio::time::Instant::now() + timeout;
    let mut interval = tokio::time::interval(std::time::Duration::from_millis(18));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut buf = [0u8; 256];
    let mut cursor = 0usize;
    let batch_size = 120usize;
    let mut ticks = 0u32;

    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => {
                tracing::warn!(
                    "[ICE-ADAPTIVE] PUNCH_TIMEOUT after {}ms (ticks={}, targets={}, local={:?}, remote={:?})",
                    started.elapsed().as_millis(),
                    ticks,
                    targets.len(),
                    local.nat_type,
                    remote.nat_type
                );
                anyhow::bail!(
                    "True P2P UDP hole punching timed out (local={:?}, remote={:?}; zero-relay mode)",
                    local.nat_type,
                    remote.nat_type
                );
            }
            _ = interval.tick() => {
                ticks += 1;
                if ticks.is_multiple_of(40) {
                    tracing::info!(
                        "[ICE-ADAPTIVE] spraying cursor={}/{} elapsed_ms={}",
                        cursor,
                        targets.len(),
                        started.elapsed().as_millis()
                    );
                }
                // Always probe primary candidates on tick 1 and every other tick, then rotate through predicted ports
                if ticks == 1 || ticks.is_multiple_of(2) {
                    for c in &remote.candidates {
                        let _ = socket.send_to(&ping, c.addr).await;
                    }
                }
                let end = (cursor + batch_size).min(targets.len());
                for &addr in &targets[cursor..end] {
                    let _ = socket.send_to(&ping, addr).await;
                }
                cursor = if end >= targets.len() { 0 } else { end };
            }
            res = socket.recv_from(&mut buf) => {
                if let Ok((len, peer)) = res {
                    if let Ok((hdr, _)) = PacketHeader::decode(&buf[..len]) {
                        if hdr.session_id == session_id {
                            if hdr.packet_type == PacketType::Ping {
                                tracing::info!(
                                    "[ICE-ADAPTIVE] RX Ping from {} -> TX Pong (elapsed_ms={})",
                                    peer,
                                    started.elapsed().as_millis()
                                );
                                let pong = encode_packet(&PacketHeader::new(PacketType::Pong, session_id, hdr.sequence), b"ICE");
                                let _ = socket.send_to(&pong, peer).await;
                                return Ok(peer);
                            } else if hdr.packet_type == PacketType::Pong {
                                tracing::info!(
                                    "[ICE-ADAPTIVE] RX Pong from {} (elapsed_ms={})",
                                    peer,
                                    started.elapsed().as_millis()
                                );
                                return Ok(peer);
                            }
                        }
                    }
                }
            }
        }
    }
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

        let c1 = vec![IceCandidate {
            addr: a1,
            kind: CandidateKind::Host,
            priority: 100,
        }];
        let c2 = vec![IceCandidate {
            addr: a2,
            kind: CandidateKind::Host,
            priority: 100,
        }];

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

        let turn_req = turn::build_turn_allocate_request(&[1u8; 12]);
        assert_eq!(turn_req.len(), 28);
        assert_eq!(&turn_req[0..2], &[0x00, 0x03]); // TURN Allocate
    }

    #[test]
    fn nat_profiling_and_adaptive_targets() {
        let cone = PeerNetworkProfile::from_candidates(vec![
            IceCandidate {
                addr: "117.7.213.189:49000".parse().unwrap(),
                kind: CandidateKind::ServerReflexive,
                priority: 80,
            },
            IceCandidate {
                addr: "117.7.213.189:49000".parse().unwrap(),
                kind: CandidateKind::ServerReflexive,
                priority: 80,
            },
        ]);
        assert_eq!(cone.nat_type, NatType::Cone);
        assert_eq!(cone.delta, 0);

        let sym = PeerNetworkProfile::from_candidates(vec![
            IceCandidate {
                addr: "59.153.251.14:3306".parse().unwrap(),
                kind: CandidateKind::ServerReflexive,
                priority: 80,
            },
            IceCandidate {
                addr: "59.153.251.14:3310".parse().unwrap(),
                kind: CandidateKind::ServerReflexive,
                priority: 80,
            },
        ]);
        assert_eq!(sym.nat_type, NatType::Symmetric);
        assert_eq!(sym.delta, 4);

        let targets = build_adaptive_targets(&cone, &sym);
        assert!(targets.contains(&"59.153.251.14:3314".parse().unwrap())); // Port_2 + 1 * Delta
        assert!(targets.contains(&"59.153.251.14:3438".parse().unwrap())); // Port_2 + 32 * Delta
        assert!(targets.contains(&"59.153.251.14:3306".parse().unwrap())); // Reverse fallback
        assert!(targets.len() >= 2000); // Birthday paradox random spray included
    }

    #[test]
    fn unknown_remote_nat_includes_lightweight_sequential_probe() {
        let cone = PeerNetworkProfile::from_candidates(vec![
            IceCandidate {
                addr: "117.7.213.189:49000".parse().unwrap(),
                kind: CandidateKind::ServerReflexive,
                priority: 80,
            },
            IceCandidate {
                addr: "117.7.213.189:49000".parse().unwrap(),
                kind: CandidateKind::ServerReflexive,
                priority: 80,
            },
        ]);
        let unknown = PeerNetworkProfile::from_candidates(vec![IceCandidate {
            addr: "59.153.251.14:40000".parse().unwrap(),
            kind: CandidateKind::ServerReflexive,
            priority: 80,
        }]);
        assert_eq!(unknown.nat_type, NatType::Unknown);
        let targets = build_adaptive_targets(&cone, &unknown);
        assert!(targets.contains(&"59.153.251.14:40001".parse().unwrap()));
        assert!(targets.contains(&"59.153.251.14:39999".parse().unwrap()));
        assert!(targets.len() <= 40);
    }

    #[test]
    fn three_srflx_profile_prefers_consistent_delta() {
        let sym = PeerNetworkProfile::from_candidates(vec![
            IceCandidate {
                addr: "59.153.251.14:30000".parse().unwrap(),
                kind: CandidateKind::ServerReflexive,
                priority: 80,
            },
            IceCandidate {
                addr: "59.153.251.14:30002".parse().unwrap(),
                kind: CandidateKind::ServerReflexive,
                priority: 80,
            },
            IceCandidate {
                addr: "59.153.251.14:30010".parse().unwrap(),
                kind: CandidateKind::ServerReflexive,
                priority: 80,
            },
        ]);
        assert_eq!(sym.nat_type, NatType::Symmetric);
        assert_eq!(sym.delta, 2);
        assert_eq!(sym.port_2, Some(30010));
    }

    #[tokio::test]
    async fn stun_multi_preserves_send_order_for_delta() {
        let s1 = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let s2 = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let a1 = s1.local_addr().unwrap();
        let a2 = s2.local_addr().unwrap();

        let h1 = tokio::spawn(async move {
            let mut buf = [0u8; 64];
            let (len, peer) = s1.recv_from(&mut buf).await.unwrap();
            let mut tx = [0u8; 12];
            tx.copy_from_slice(&buf[8..20]);
            // Intentionally delay STUN #1 so STUN #2 arrives FIRST
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            let resp =
                stun::build_stun_binding_response(&tx, "203.0.113.10:40000".parse().unwrap());
            let _ = s1.send_to(&resp, peer).await;
            let _ = len;
        });
        let h2 = tokio::spawn(async move {
            let mut buf = [0u8; 64];
            let (len, peer) = s2.recv_from(&mut buf).await.unwrap();
            let mut tx = [0u8; 12];
            tx.copy_from_slice(&buf[8..20]);
            // Reply immediately with the higher port
            let resp =
                stun::build_stun_binding_response(&tx, "203.0.113.10:40004".parse().unwrap());
            let _ = s2.send_to(&resp, peer).await;
            let _ = len;
        });

        let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let mapped = stun::query_stun_multi(&client, &[a1, a2]).await;
        let _ = tokio::join!(h1, h2);

        assert_eq!(mapped.len(), 2);
        assert_eq!(mapped[0].0, a1);
        assert_eq!(mapped[0].1.port(), 40000);
        assert_eq!(mapped[1].0, a2);
        assert_eq!(mapped[1].1.port(), 40004);
    }

    #[test]
    fn is_same_lan_ignores_warp_tunnel_and_exit_ips() {
        let warp_a = PeerNetworkProfile::from_candidates(vec![
            IceCandidate {
                addr: "172.16.0.2:48000".parse().unwrap(),
                kind: CandidateKind::Host,
                priority: 100,
            },
            IceCandidate {
                addr: "104.28.222.75:64626".parse().unwrap(),
                kind: CandidateKind::ServerReflexive,
                priority: 80,
            },
        ]);
        let warp_b = PeerNetworkProfile::from_candidates(vec![
            IceCandidate {
                addr: "172.16.0.2:50730".parse().unwrap(),
                kind: CandidateKind::Host,
                priority: 100,
            },
            IceCandidate {
                addr: "104.28.222.75:18741".parse().unwrap(),
                kind: CandidateKind::ServerReflexive,
                priority: 80,
            },
        ]);
        assert!(!is_same_lan(&warp_a, &warp_b));

        let wifi_warp_a = PeerNetworkProfile::from_candidates(vec![
            IceCandidate {
                addr: "192.168.50.119:48000".parse().unwrap(),
                kind: CandidateKind::Host,
                priority: 100,
            },
            IceCandidate {
                addr: "172.16.0.2:48000".parse().unwrap(),
                kind: CandidateKind::Host,
                priority: 100,
            },
            IceCandidate {
                addr: "104.28.222.75:64626".parse().unwrap(),
                kind: CandidateKind::ServerReflexive,
                priority: 80,
            },
        ]);
        let wifi_warp_b = PeerNetworkProfile::from_candidates(vec![
            IceCandidate {
                addr: "192.168.50.173:50730".parse().unwrap(),
                kind: CandidateKind::Host,
                priority: 100,
            },
            IceCandidate {
                addr: "172.16.0.2:50730".parse().unwrap(),
                kind: CandidateKind::Host,
                priority: 100,
            },
            IceCandidate {
                addr: "104.28.222.75:18741".parse().unwrap(),
                kind: CandidateKind::ServerReflexive,
                priority: 80,
            },
        ]);
        assert!(is_same_lan(&wifi_warp_a, &wifi_warp_b));
        assert!(is_warp_tunnel_ipv4("172.16.0.2".parse().unwrap()));
        assert!(!is_warp_tunnel_ipv4("192.168.50.119".parse().unwrap()));
        assert!(is_warp_exit_ipv4("104.28.222.75".parse().unwrap()));
        assert!(!is_warp_exit_ipv4("117.0.134.22".parse().unwrap()));
    }
}
