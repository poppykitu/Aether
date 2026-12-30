use crate::ipc::HostEventSink;
use crate::security::ApprovalGate;
use aether_nat::signaling_client::{SignalMsg, SignalingClient};
use aether_nat::stun::PeerNetworkProfile;
use aether_nat::{build_adaptive_targets, profile_nat_with_rx};
use aether_proto::{encode_packet, ClientPermissions, HostConfig, PacketHeader, PacketType};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::sync::broadcast;
use tracing::{info, warn};

#[derive(Debug, Clone)]
pub struct PendingSessionAuth {
    pub permissions: ClientPermissions,
    pub expected_pubkey: Option<Vec<u8>>,
}

pub type PendingAuthMap = Arc<Mutex<HashMap<u32, PendingSessionAuth>>>;

#[derive(Debug, Clone)]
pub struct SignalingEndpointConfig {
    pub signal_url: String,
    pub stun_addr: String,
    pub auth_token: String,
    pub device_id: String,
    pub device_name: String,
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_signaling_task(
    sock: Arc<UdpSocket>,
    stun_bcast_tx: broadcast::Sender<Vec<u8>>,
    host_pub_b64: String,
    pending_auths: PendingAuthMap,
    approval_gate: Arc<ApprovalGate>,
    host_config: Arc<RwLock<HostConfig>>,
    active_session_id: Arc<AtomicU32>,
    shutdown_flag: Arc<AtomicBool>,
    sink: HostEventSink,
    endpoint: SignalingEndpointConfig,
) -> anyhow::Result<tokio::task::JoinHandle<()>> {
    let signal_url = endpoint.signal_url;
    let stun_str = endpoint.stun_addr;
    let token = endpoint.auth_token;
    let dev_id = endpoint.device_id;
    let dev_name = endpoint.device_name;

    let handle = tokio::spawn(async move {
        let mut cached_stun_addr = None;
        while !shutdown_flag.load(Ordering::Relaxed) {
            let stun_addr = match cached_stun_addr {
                Some(a) => a,
                None => match aether_nat::resolve_stun_addr(&stun_str).await {
                    Ok(a) => {
                        cached_stun_addr = Some(a);
                        a
                    }
                    Err(e) => {
                        warn!("STUN resolve failed for {stun_str} (retrying in 3s): {e}");
                        tokio::time::sleep(Duration::from_secs(3)).await;
                        continue;
                    }
                },
            };
            let Ok((mut client, sub, _)) = SignalingClient::connect_and_register(
                &signal_url,
                &token,
                &dev_id,
                &dev_name,
                true,
                &host_pub_b64,
            )
            .await
            .map_err(|e| warn!("Signaling connection failed (retrying in 5s): {e}")) else {
                tokio::time::sleep(Duration::from_secs(5)).await;
                continue;
            };

            info!("Registered on GCP signaling as sub={sub}, device={dev_id}");
            let mut keepalive = tokio::time::interval(Duration::from_secs(25));
            keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            keepalive.tick().await;
            let mut last_activity = Instant::now();
            loop {
                let msg = tokio::select! {
                    res = client.recv_activity() => {
                        match res {
                            Ok(Some(m)) => {
                                last_activity = Instant::now();
                                m
                            }
                            Ok(None) => {
                                last_activity = Instant::now();
                                continue;
                            }
                            Err(e) => {
                                warn!("Signaling recv ended: {e}");
                                break;
                            }
                        }
                    }
                    _ = keepalive.tick() => {
                        if last_activity.elapsed() >= Duration::from_secs(60) {
                            warn!("Signaling keepalive Pong timeout (>60s); reconnecting...");
                            break;
                        }
                        if let Err(e) = client.ping().await {
                            warn!("Signaling keepalive ping failed: {e}");
                            break;
                        }
                        continue;
                    }
                };
                let SignalMsg::IncomingConnect {
                    from_device_id,
                    from_user_sub,
                    permissions,
                    session_id,
                    candidates,
                    noise_public_key_b64,
                    profile,
                } = msg
                else {
                    continue;
                };

                info!(
                    "IncomingConnect from={from_device_id} sub={from_user_sub} perms={permissions:?} session={session_id}"
                );
                if approval_gate.is_blocked(&from_device_id) {
                    warn!("Rejecting IncomingConnect from={from_device_id}: device is blocked");
                    let _ = client
                        .send(&SignalMsg::ConnectAnswer {
                            target_device_id: from_device_id,
                            session_id,
                            accepted: false,
                            candidates: Vec::new(),
                            noise_public_key_b64: String::new(),
                            profile: None,
                        })
                        .await;
                    continue;
                }
                let busy_session = active_session_id.load(Ordering::SeqCst);
                let reject_when_busy = host_config
                    .read()
                    .map(|c| c.reject_when_busy)
                    .unwrap_or(true);
                if busy_session != 0 && reject_when_busy {
                    warn!(
                        "Rejecting IncomingConnect from={from_device_id}: host is busy with active session={busy_session}"
                    );
                    let _ = client
                        .send(&SignalMsg::ConnectAnswer {
                            target_device_id: from_device_id,
                            session_id,
                            accepted: false,
                            candidates: Vec::new(),
                            noise_public_key_b64: String::new(),
                            profile: None,
                        })
                        .await;
                    continue;
                }
                if !approval_gate.is_auto_trusted(&sub, &from_user_sub, &from_device_id) {
                    let allowed = approval_gate
                        .request_approval(
                            &from_device_id,
                            &from_user_sub,
                            permissions,
                            Duration::from_secs(20),
                            |ev| sink(ev),
                        )
                        .await;
                    if !allowed {
                        warn!(
                            "Rejected IncomingConnect from={from_device_id} sub={from_user_sub} (denied or timed out)"
                        );
                        let _ = client
                            .send(&SignalMsg::ConnectAnswer {
                                target_device_id: from_device_id,
                                session_id,
                                accepted: false,
                                candidates: Vec::new(),
                                noise_public_key_b64: String::new(),
                                profile: None,
                            })
                            .await;
                        continue;
                    }
                }
                let expected_pubkey = B64
                    .decode(noise_public_key_b64.trim())
                    .ok()
                    .filter(|v| !v.is_empty());
                if let Ok(mut map) = pending_auths.lock() {
                    map.insert(
                        session_id,
                        PendingSessionAuth {
                            permissions,
                            expected_pubkey,
                        },
                    );
                }

                let mut stun_rx = stun_bcast_tx.subscribe();
                let my_profile = profile_nat_with_rx(&sock, stun_addr, Some(&mut stun_rx)).await;
                let remote_profile =
                    profile.unwrap_or_else(|| PeerNetworkProfile::from_candidates(candidates));
                info!(
                    "True P2P NAT profile: local={:?} (cands={}), remote={:?} (cands={})",
                    my_profile.nat_type,
                    my_profile.candidates.len(),
                    remote_profile.nat_type,
                    remote_profile.candidates.len()
                );

                let _ = client
                    .send(&SignalMsg::ConnectAnswer {
                        target_device_id: from_device_id,
                        session_id,
                        accepted: true,
                        candidates: my_profile.candidates.clone(),
                        noise_public_key_b64: host_pub_b64.clone(),
                        profile: Some(my_profile.clone()),
                    })
                    .await;

                spawn_udp_spray(Arc::clone(&sock), session_id, &my_profile, &remote_profile);
            }
            warn!("Signaling WebSocket closed; reconnecting in 3s...");
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    });

    Ok(handle)
}

fn spawn_udp_spray(
    sock: Arc<UdpSocket>,
    session_id: u32,
    my_profile: &PeerNetworkProfile,
    remote_profile: &PeerNetworkProfile,
) {
    let targets = build_adaptive_targets(my_profile, remote_profile);
    let primary_cands = remote_profile.candidates.clone();
    info!(
        "Host starting adaptive UDP spray: session={session_id} primary_cands={} predicted+spray_targets={}",
        primary_cands.len(),
        targets.len()
    );
    let ping = encode_packet(&PacketHeader::new(PacketType::Ping, session_id, 1), b"ICE");
    tokio::spawn(async move {
        let mut cursor = 0usize;
        let batch_size = 100usize;
        for tick in 0..280u32 {
            for c in &primary_cands {
                let _ = sock.send_to(&ping, c.addr).await;
            }
            if !targets.is_empty() {
                let end = (cursor + batch_size).min(targets.len());
                for &addr in &targets[cursor..end] {
                    let _ = sock.send_to(&ping, addr).await;
                }
                cursor = if end >= targets.len() { 0 } else { end };
            }
            if tick % 80 == 79 {
                info!(
                    "Host spray progress: session={session_id} tick={}/280 cursor={}/{}",
                    tick + 1,
                    cursor,
                    targets.len()
                );
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        info!("Host spray finished (7s) for session={session_id}");
    });
}
