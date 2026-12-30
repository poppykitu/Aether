use aether_nat::signaling_client::{SignalMsg, SignalingClient};
use aether_nat::stun::{build_stun_binding_response, PeerNetworkProfile};
use aether_nat::{profile_nat, punch_udp_hole_adaptive_multi, tune_low_latency_udp_socket};
use aether_proto::{encode_packet, PacketHeader, PacketType};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(String::as_str).unwrap_or("");
    match mode {
        "stun" => {
            let bind = args.get(2).map(String::as_str).unwrap_or("0.0.0.0:3479");
            run_stun_server(bind).await
        }
        "host" => {
            let signal_url = args
                .get(2)
                .map(String::as_str)
                .unwrap_or("ws://127.0.0.1:8443/ws");
            let stun_addr: SocketAddr = args
                .get(3)
                .map(String::as_str)
                .unwrap_or("127.0.0.1:3478")
                .parse()?;
            let device_id = args.get(4).map(String::as_str).unwrap_or("aether-lab-host");
            run_host(signal_url, stun_addr, device_id).await
        }
        "client" => {
            let signal_url = args
                .get(2)
                .map(String::as_str)
                .unwrap_or("ws://127.0.0.1:8443/ws");
            let stun_addr: SocketAddr = args
                .get(3)
                .map(String::as_str)
                .unwrap_or("127.0.0.1:3478")
                .parse()?;
            let target_id = args.get(4).map(String::as_str).unwrap_or("aether-lab-host");
            run_client(signal_url, stun_addr, target_id).await
        }
        "clone-host" => {
            let signal_url = args
                .get(2)
                .map(String::as_str)
                .unwrap_or("ws://127.0.0.1:8443/ws");
            let stun1: SocketAddr = args
                .get(3)
                .map(String::as_str)
                .unwrap_or("127.0.0.1:3478")
                .parse()?;
            let stun2: SocketAddr = args
                .get(4)
                .map(String::as_str)
                .unwrap_or("127.0.0.1:3479")
                .parse()?;
            let device_id = args
                .get(5)
                .map(String::as_str)
                .unwrap_or("aether-clone-host");
            let nat_mode = args.get(6).map(String::as_str).unwrap_or("symmetric_seq");
            let base_port: u16 = args.get(7).and_then(|s| s.parse().ok()).unwrap_or(41000);
            let delta: u16 = args.get(8).and_then(|s| s.parse().ok()).unwrap_or(4);
            let bind_ip: std::net::IpAddr = args
                .get(9)
                .and_then(|s| s.parse().ok())
                .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
            run_clone_host(
                signal_url, stun1, stun2, device_id, nat_mode, base_port, delta, bind_ip,
            )
            .await
        }
        _ => {
            eprintln!("Usage:");
            eprintln!("  nat_probe stun <bind_addr>");
            eprintln!("  nat_probe host <signal_ws_url> <stun_addr> <device_id>");
            eprintln!("  nat_probe client <signal_ws_url> <stun_addr> <target_device_id>");
            eprintln!("  nat_probe clone-host <signal_ws_url> <stun1> <stun2> <device_id> <symmetric_seq|symmetric_random> [base_port] [delta] [bind_ip]");
            std::process::exit(2);
        }
    }
}

async fn run_stun_server(bind: &str) -> anyhow::Result<()> {
    let sock = UdpSocket::bind(bind).await?;
    println!("[STUN2] Listening on {}", sock.local_addr()?);
    let mut buf = [0u8; 512];
    loop {
        let (len, peer) = sock.recv_from(&mut buf).await?;
        if len >= 20
            && u16::from_be_bytes([buf[0], buf[1]]) == 0x0001
            && u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]) == 0x2112_A442
        {
            let mut tx_id = [0u8; 12];
            tx_id.copy_from_slice(&buf[8..20]);
            let resp = build_stun_binding_response(&tx_id, peer);
            let _ = sock.send_to(&resp, peer).await;
            println!("[STUN2] Binding request from {peer}");
        }
    }
}

fn new_tuned_udp() -> anyhow::Result<Arc<UdpSocket>> {
    let std_sock = std::net::UdpSocket::bind("0.0.0.0:0")?;
    std_sock.set_nonblocking(true)?;
    tune_low_latency_udp_socket(&std_sock, 1024 * 1024, 2 * 1024 * 1024);
    Ok(Arc::new(UdpSocket::from_std(std_sock)?))
}

async fn verify_echo(
    sock: &UdpSocket,
    peer: SocketAddr,
    session_id: u32,
    is_host: bool,
) -> anyhow::Result<()> {
    let mut buf = [0u8; 256];
    if is_host {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if let Ok(Ok((len, from))) =
                tokio::time::timeout(Duration::from_millis(500), sock.recv_from(&mut buf)).await
            {
                if let Ok((hdr, payload)) = PacketHeader::decode(&buf[..len]) {
                    if hdr.session_id == session_id && hdr.packet_type == PacketType::Ping {
                        let pong = encode_packet(
                            &PacketHeader::new(PacketType::Pong, session_id, hdr.sequence),
                            payload,
                        );
                        let _ = sock.send_to(&pong, from).await;
                        println!("[HOST] Echoed Ping seq={} from {from}", hdr.sequence);
                        return Ok(());
                    }
                }
            }
        }
        anyhow::bail!("host did not receive verification Ping");
    } else {
        let deadline = Instant::now() + Duration::from_secs(3);
        let ping = encode_packet(
            &PacketHeader::new(PacketType::Ping, session_id, 999),
            b"VERIFY",
        );
        let mut interval = tokio::time::interval(Duration::from_millis(200));
        loop {
            tokio::select! {
                _ = tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)) => {
                    anyhow::bail!("client did not receive verification Pong");
                }
                _ = interval.tick() => {
                    let _ = sock.send_to(&ping, peer).await;
                }
                res = sock.recv_from(&mut buf) => {
                    if let Ok((len, from)) = res {
                        if let Ok((hdr, _)) = PacketHeader::decode(&buf[..len]) {
                            if hdr.session_id == session_id && hdr.packet_type == PacketType::Pong && hdr.sequence == 999 {
                                println!("[CLIENT] Verified bidirectional UDP with {from}");
                                return Ok(());
                            }
                        }
                    }
                }
            }
        }
    }
}

async fn run_host(signal_url: &str, stun_addr: SocketAddr, device_id: &str) -> anyhow::Result<()> {
    let (mut client, sub, _) = SignalingClient::connect_and_register(
        signal_url,
        "dev:owner",
        device_id,
        "Aether-Lab-Host",
        true,
        "bGFiLWhvc3Q=",
    )
    .await?;
    println!("[HOST] Registered on {signal_url} as sub={sub}, device_id={device_id}");

    loop {
        let msg = client.recv().await?;
        if let SignalMsg::IncomingConnect {
            from_device_id,
            session_id,
            candidates,
            profile,
            ..
        } = msg
        {
            let sock = new_tuned_udp()?;
            let t0 = Instant::now();
            let my_profile = profile_nat(&sock, stun_addr).await;
            let remote_profile =
                profile.unwrap_or_else(|| PeerNetworkProfile::from_candidates(candidates));
            println!(
                "[HOST] Local NAT={:?} ip={:?} p1={:?} p2={:?} delta={} | Remote NAT={:?} p1={:?} p2={:?} delta={}",
                my_profile.nat_type,
                my_profile.public_ip,
                my_profile.port_1,
                my_profile.port_2,
                my_profile.delta,
                remote_profile.nat_type,
                remote_profile.port_1,
                remote_profile.port_2,
                remote_profile.delta
            );
            client
                .send(&SignalMsg::ConnectAnswer {
                    target_device_id: from_device_id,
                    session_id,
                    accepted: true,
                    candidates: my_profile.candidates.clone(),
                    noise_public_key_b64: "bGFiLWhvc3Q=".to_string(),
                    profile: Some(my_profile.clone()),
                })
                .await?;

            match punch_udp_hole_adaptive_multi(
                Arc::clone(&sock),
                &my_profile,
                &remote_profile,
                session_id,
                Duration::from_secs(8),
            )
            .await
            {
                Ok((winning_sock, peer)) => {
                    println!(
                        "[HOST] PUNCH_OK local={} remote={} elapsed_ms={}",
                        winning_sock.local_addr()?,
                        peer,
                        t0.elapsed().as_millis()
                    );
                    let _ = verify_echo(&winning_sock, peer, session_id, true).await;
                }
                Err(e) => {
                    println!(
                        "[HOST] PUNCH_FAIL elapsed_ms={} err={e:#}",
                        t0.elapsed().as_millis()
                    );
                }
            }
        }
    }
}

async fn run_client(
    signal_url: &str,
    stun_addr: SocketAddr,
    target_id: &str,
) -> anyhow::Result<()> {
    let sock = new_tuned_udp()?;
    let t0 = Instant::now();
    let (mut sig, sub, _) = SignalingClient::connect_and_register(
        signal_url,
        "dev:owner",
        "aether-lab-client",
        "Aether-Lab-Client",
        false,
        "bGFiLWNsaWVudA==",
    )
    .await?;
    println!("[CLIENT] Signaling OK sub={sub}");

    let my_profile = profile_nat(&sock, stun_addr).await;
    println!(
        "[CLIENT] Local NAT={:?} ip={:?} p1={:?} p2={:?} delta={}",
        my_profile.nat_type,
        my_profile.public_ip,
        my_profile.port_1,
        my_profile.port_2,
        my_profile.delta
    );
    let session_id: u32 = rand::random();
    sig.send(&SignalMsg::ConnectRequest {
        target_device_id: target_id.to_string(),
        invite_code: None,
        session_id,
        candidates: my_profile.candidates.clone(),
        profile: Some(my_profile.clone()),
    })
    .await?;

    let (remote_cands, remote_profile_opt) = loop {
        match sig.recv().await? {
            SignalMsg::ConnectAnswer {
                accepted: true,
                candidates,
                profile,
                ..
            } => break (candidates, profile),
            SignalMsg::ConnectAnswer {
                accepted: false, ..
            } => anyhow::bail!("rejected"),
            SignalMsg::Error { message } => anyhow::bail!("{message}"),
            _ => {}
        }
    };
    let remote_profile =
        remote_profile_opt.unwrap_or_else(|| PeerNetworkProfile::from_candidates(remote_cands));
    println!(
        "[CLIENT] Remote NAT={:?} ip={:?} p1={:?} p2={:?} delta={}",
        remote_profile.nat_type,
        remote_profile.public_ip,
        remote_profile.port_1,
        remote_profile.port_2,
        remote_profile.delta
    );

    let (winning_sock, peer) = punch_udp_hole_adaptive_multi(
        Arc::clone(&sock),
        &my_profile,
        &remote_profile,
        session_id,
        Duration::from_secs(8),
    )
    .await?;
    println!(
        "[CLIENT] PUNCH_OK local={} remote={} elapsed_ms={}",
        winning_sock.local_addr()?,
        peer,
        t0.elapsed().as_millis()
    );
    verify_echo(&winning_sock, peer, session_id, false).await?;
    Ok(())
}

/// Simulates a real RFC 4787 Symmetric NAT (Address-and-Port-Dependent Mapping + Filtering)
/// on a dedicated port/range (`symmetric_seq` with `base_port + k*delta`, or `symmetric_random`)
/// for testing against `aether-android` or `nat_probe client`.
#[allow(clippy::too_many_arguments)]
async fn run_clone_host(
    signal_url: &str,
    stun1: SocketAddr,
    stun2: SocketAddr,
    device_id: &str,
    nat_mode: &str,
    base_port: u16,
    delta: u16,
    bind_ip: std::net::IpAddr,
) -> anyhow::Result<()> {
    use aether_nat::build_adaptive_targets;
    use aether_nat::stun::{query_stun, CandidateKind, IceCandidate};

    let (mut client, sub, _) = SignalingClient::connect_and_register(
        signal_url,
        "dev:owner",
        device_id,
        "Aether-CloneNAT-Host",
        true,
        "bGFiLWhvc3Q=",
    )
    .await?;
    println!("[CLONE-NAT] Registered on {signal_url} as sub={sub}, device_id={device_id}, mode={nat_mode}, base_port={base_port}, delta={delta}");

    let mut next_port = base_port;
    let alloc_sock = |next_p: &mut u16| -> anyhow::Result<Arc<UdpSocket>> {
        if nat_mode == "symmetric_seq" {
            let port = *next_p;
            *next_p = next_p.saturating_add(delta);
            let s = std::net::UdpSocket::bind(SocketAddr::new(bind_ip, port))?;
            s.set_nonblocking(true)?;
            tune_low_latency_udp_socket(&s, 1024 * 1024, 2 * 1024 * 1024);
            Ok(Arc::new(UdpSocket::from_std(s)?))
        } else {
            for _ in 0..16 {
                let port = 30000 + (rand::random::<u16>() % 30000);
                if let Ok(s) = std::net::UdpSocket::bind(SocketAddr::new(bind_ip, port)) {
                    s.set_nonblocking(true)?;
                    tune_low_latency_udp_socket(&s, 1024 * 1024, 2 * 1024 * 1024);
                    return Ok(Arc::new(UdpSocket::from_std(s)?));
                }
            }
            let s = std::net::UdpSocket::bind(SocketAddr::new(bind_ip, 0))?;
            s.set_nonblocking(true)?;
            tune_low_latency_udp_socket(&s, 1024 * 1024, 2 * 1024 * 1024);
            Ok(Arc::new(UdpSocket::from_std(s)?))
        }
    };

    loop {
        let msg = client.recv().await?;
        if let SignalMsg::IncomingConnect {
            from_device_id,
            session_id,
            candidates,
            profile,
            ..
        } = msg
        {
            let t0 = Instant::now();
            // Symmetric NAT allocates a distinct external port per destination (STUN1, STUN2, then Peer)
            let s_stun1 = alloc_sock(&mut next_port)?;
            let s_stun2 = alloc_sock(&mut next_port)?;
            let srflx1 = query_stun(&s_stun1, stun1).await?;
            let srflx2 = query_stun(&s_stun2, stun2).await?;

            let my_profile = PeerNetworkProfile::from_candidates(vec![
                IceCandidate {
                    addr: srflx1,
                    kind: CandidateKind::ServerReflexive,
                    priority: 80,
                },
                IceCandidate {
                    addr: srflx2,
                    kind: CandidateKind::ServerReflexive,
                    priority: 80,
                },
            ]);
            let remote_profile =
                profile.unwrap_or_else(|| PeerNetworkProfile::from_candidates(candidates));

            println!(
                "[CLONE-NAT] Profiled Host NAT={:?} ip={:?} p1={:?} p2={:?} delta={} | Remote NAT={:?} cands={:?}",
                my_profile.nat_type,
                my_profile.public_ip,
                my_profile.port_1,
                my_profile.port_2,
                my_profile.delta,
                remote_profile.nat_type,
                remote_profile.candidates
            );

            client
                .send(&SignalMsg::ConnectAnswer {
                    target_device_id: from_device_id,
                    session_id,
                    accepted: true,
                    candidates: my_profile.candidates.clone(),
                    noise_public_key_b64: "bGFiLWhvc3Q=".to_string(),
                    profile: Some(my_profile.clone()),
                })
                .await?;

            // Allocate the 3rd NAT mapping for the peer connection (Port_2 + delta in seq mode, random in random mode)
            let peer_sock = alloc_sock(&mut next_port)?;
            let nat_mapped_local = peer_sock.local_addr()?;
            println!("[CLONE-NAT] Allocated NAT mapping for peer session: {nat_mapped_local}");

            let targets = build_adaptive_targets(&my_profile, &remote_profile);
            let ping = encode_packet(&PacketHeader::new(PacketType::Ping, session_id, 1), b"ICE");
            let mut interval = tokio::time::interval(Duration::from_millis(35));
            let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
            let mut buf = [0u8; 256];
            let mut cursor = 0usize;
            let mut punched_peer: Option<SocketAddr> = None;

            loop {
                tokio::select! {
                    _ = tokio::time::sleep_until(deadline) => {
                        println!("[CLONE-NAT] PUNCH_FAIL elapsed_ms={}", t0.elapsed().as_millis());
                        break;
                    }
                    _ = interval.tick() => {
                        for c in &remote_profile.candidates {
                            let _ = peer_sock.send_to(&ping, c.addr).await;
                        }
                        if !targets.is_empty() {
                            let end = (cursor + 40).min(targets.len());
                            for &addr in &targets[cursor..end] {
                                let _ = peer_sock.send_to(&ping, addr).await;
                            }
                            cursor = if end >= targets.len() { 0 } else { end };
                        }
                    }
                    res = peer_sock.recv_from(&mut buf) => {
                        if let Ok((len, from)) = res {
                            // Strict Address-and-Port-Dependent Filtering: only accept from a target we sent to
                            if !targets.contains(&from) && !remote_profile.candidates.iter().any(|c| c.addr == from) {
                                continue;
                            }
                            if let Ok((hdr, _)) = PacketHeader::decode(&buf[..len]) {
                                if hdr.session_id == session_id && (hdr.packet_type == PacketType::Ping || hdr.packet_type == PacketType::Pong) {
                                    if hdr.packet_type == PacketType::Ping {
                                        let pong = encode_packet(&PacketHeader::new(PacketType::Pong, session_id, hdr.sequence), b"ICE");
                                        let _ = peer_sock.send_to(&pong, from).await;
                                    }
                                    punched_peer = Some(from);
                                    println!(
                                        "[CLONE-NAT] PUNCH_OK nat_port={} remote={} elapsed_ms={}",
                                        nat_mapped_local,
                                        from,
                                        t0.elapsed().as_millis()
                                    );
                                    break;
                                }
                            }
                        }
                    }
                }
            }

            if let Some(peer) = punched_peer {
                let _ = verify_echo(&peer_sock, peer, session_id, true).await;
            }
        }
    }
}
