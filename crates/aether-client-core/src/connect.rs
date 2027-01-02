use aether_nat::mdns::discover_lan_host;
use aether_nat::signaling_client::{SignalMsg, SignalingClient};
use aether_nat::stun::PeerNetworkProfile;
use aether_nat::{
    profile_nat, punch_udp_hole_adaptive_multi, resolve_stun_addr, tune_low_latency_udp_socket,
};
use aether_proto::AetherKeypair;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;

/// How the client locates the target host.
#[derive(Debug, Clone)]
pub enum ConnectTarget {
    /// Direct UDP address (`ip:port` or `ip` defaulting to port `48000`).
    Direct { addr: String },
    /// Listen for LAN mDNS/UDP beacons for up to `timeout`.
    LanDiscover { timeout: Duration },
    /// Connect via Aether signaling server + STUN + adaptive UDP hole punching.
    Signaling {
        signal_url: String,
        stun_addr: String,
        auth_token: String,
        device_id: String,
        device_name: String,
        target_device_id: String,
        invite_code: Option<String>,
    },
}

/// Parameters for establishing the underlying UDP transport to a host.
pub struct ConnectParams<'a> {
    pub target: ConnectTarget,
    pub client_kp: &'a AetherKeypair,
    pub session_id: u32,
    pub recv_buf_bytes: usize,
    pub send_buf_bytes: usize,
    pub punch_timeout: Duration,
}

/// Connected UDP socket + resolved remote endpoint + optional expected Noise static key.
pub struct ConnectedHost {
    pub sock: Arc<UdpSocket>,
    pub host_addr: SocketAddr,
    pub expected_host_pub: Option<Vec<u8>>,
}

/// Resolves the host endpoint (direct LAN, LAN beacon, or signaling + P2P hole punch)
/// while honoring cancellation via `should_stop`.
///
/// Returns `Ok(None)` if cancelled via `should_stop`.
pub async fn connect_to_host<F, L>(
    params: ConnectParams<'_>,
    should_stop: F,
    mut on_log: L,
) -> anyhow::Result<Option<ConnectedHost>>
where
    F: Fn() -> bool,
    L: FnMut(&str),
{
    let std_sock = std::net::UdpSocket::bind("0.0.0.0:0")?;
    std_sock.set_nonblocking(true)?;
    tune_low_latency_udp_socket(&std_sock, params.send_buf_bytes, params.recv_buf_bytes);
    let sock = Arc::new(UdpSocket::from_std(std_sock)?);

    match params.target {
        ConnectTarget::Direct { addr } => {
            let addr_str = if addr.contains(':') {
                addr
            } else {
                format!("{addr}:48000")
            };
            on_log(&format!("Direct LAN target: {addr_str}"));
            Ok(Some(ConnectedHost {
                sock,
                host_addr: addr_str.parse()?,
                expected_host_pub: None,
            }))
        }
        ConnectTarget::LanDiscover { timeout } => {
            on_log("No host IP specified; listening for Aether LAN beacon...");
            let (beacon, addr) = tokio::select! {
                res = discover_lan_host(timeout) => res?,
                _ = wait_until_stopped(&should_stop) => return Ok(None),
            };
            on_log(&format!(
                "Discovered Aether Host '{}' at {addr}",
                beacon.device_name
            ));
            Ok(Some(ConnectedHost {
                sock,
                host_addr: addr,
                expected_host_pub: None,
            }))
        }
        ConnectTarget::Signaling {
            signal_url,
            stun_addr,
            auth_token,
            device_id,
            device_name,
            target_device_id,
            invite_code,
        } => {
            on_log(&format!("Connecting signaling: {signal_url}"));
            let resolved_stun = resolve_stun_addr(&stun_addr).await?;
            if should_stop() {
                return Ok(None);
            }
            let (mut sig, sub, _) = SignalingClient::connect_and_register(
                &signal_url,
                &auth_token,
                &device_id,
                &device_name,
                false,
                &B64.encode(&params.client_kp.public),
            )
            .await?;
            on_log(&format!(
                "Signaling OK (sub={sub}). Multi-STUN profiling via {resolved_stun}..."
            ));
            let my_profile = profile_nat(&sock, resolved_stun).await;
            if should_stop() {
                return Ok(None);
            }
            on_log(&format!(
                "Client NAT={:?} (ip={:?}, p1={:?}, p2={:?}, delta={}), cands={:?}",
                my_profile.nat_type,
                my_profile.public_ip,
                my_profile.port_1,
                my_profile.port_2,
                my_profile.delta,
                my_profile.candidates
            ));
            sig.send(&SignalMsg::ConnectRequest {
                target_device_id: target_device_id.clone(),
                invite_code: invite_code.filter(|s| !s.trim().is_empty()),
                session_id: params.session_id,
                candidates: my_profile.candidates.clone(),
                profile: Some(my_profile.clone()),
            })
            .await?;
            on_log(&format!("Waiting ConnectAnswer from {target_device_id}..."));

            let answer_deadline = tokio::time::Instant::now() + Duration::from_secs(15);
            let (remote_cands, remote_profile_opt, host_pub_b64) = loop {
                if should_stop() {
                    return Ok(None);
                }
                if tokio::time::Instant::now() >= answer_deadline {
                    anyhow::bail!("Timed out waiting ConnectAnswer from {target_device_id} (15s)");
                }
                match tokio::time::timeout(Duration::from_millis(100), sig.recv()).await {
                    Ok(Ok(SignalMsg::ConnectAnswer {
                        accepted: true,
                        candidates,
                        profile,
                        noise_public_key_b64,
                        ..
                    })) => break (candidates, profile, noise_public_key_b64),
                    Ok(Ok(SignalMsg::ConnectAnswer {
                        accepted: false, ..
                    })) => anyhow::bail!("host rejected connection"),
                    Ok(Ok(SignalMsg::Error { message })) => anyhow::bail!("{message}"),
                    Ok(Ok(_)) => {}
                    Ok(Err(e)) => return Err(e),
                    Err(_) => continue,
                }
            };

            let remote_profile = remote_profile_opt
                .unwrap_or_else(|| PeerNetworkProfile::from_candidates(remote_cands));
            on_log(&format!(
                "Host NAT={:?} (ip={:?}, p1={:?}, p2={:?}, delta={}), cands={:?}. True P2P punching...",
                remote_profile.nat_type,
                remote_profile.public_ip,
                remote_profile.port_1,
                remote_profile.port_2,
                remote_profile.delta,
                remote_profile.candidates
            ));

            let (winning_sock, punched) = tokio::select! {
                res = punch_udp_hole_adaptive_multi(
                    Arc::clone(&sock),
                    &my_profile,
                    &remote_profile,
                    params.session_id,
                    params.punch_timeout,
                ) => res?,
                _ = wait_until_stopped(&should_stop) => return Ok(None),
            };
            on_log(&format!(
                "True P2P UDP punched: local={:?} -> remote={punched}",
                winning_sock.local_addr().ok()
            ));
            let expected_pub = B64
                .decode(host_pub_b64.trim())
                .ok()
                .filter(|v| !v.is_empty());
            Ok(Some(ConnectedHost {
                sock: winning_sock,
                host_addr: punched,
                expected_host_pub: expected_pub,
            }))
        }
    }
}

async fn wait_until_stopped<F: Fn() -> bool>(should_stop: &F) {
    while !should_stop() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
