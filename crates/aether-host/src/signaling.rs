use crate::ipc::HostEventSink;
use crate::prewarm::PrewarmCoordinator;
use crate::security::ApprovalGate;
use aether_nat::signaling_client::{SignalMsg, SignalingClient};
use aether_nat::stun::PeerNetworkProfile;
use aether_nat::{build_adaptive_targets, profile_nat_with_rx, warm_upnp_mapping};
use aether_proto::{encode_packet, ClientPermissions, HostConfig, PacketHeader, PacketType};
use aether_win_native::InputInjector;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::sync::broadcast;
use tracing::{info, warn};

const HOST_PROFILE_TTL: Duration = Duration::from_secs(300);
const HOST_PROFILE_BG_REFRESH: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
struct CachedHostProfile {
    profile: PeerNetworkProfile,
    updated_at: Instant,
}

type SharedHostProfileCache = Arc<Mutex<Option<CachedHostProfile>>>;

#[derive(Debug, Clone)]
pub struct PendingSessionAuth {
    pub from_device_id: String,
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
    injector: Arc<InputInjector>,
    prewarm: PrewarmCoordinator,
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
            let profile_cache: SharedHostProfileCache = Arc::new(Mutex::new(None));
            // Pre-warm Host NAT profile + UPnP port mapping in the background so IncomingConnect
            // answers with zero STUN/UPnP stall.
            spawn_profile_refresh(
                Arc::clone(&sock),
                stun_bcast_tx.clone(),
                stun_addr,
                Arc::clone(&profile_cache),
                true,
            );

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
                            from_device_id: from_device_id.clone(),
                            permissions,
                            expected_pubkey,
                        },
                    );
                }

                let req_started = Instant::now();
                // Start pre-warming VDD + privacy blank + Tablet Mode + DXGI capture immediately
                // in parallel with ConnectAnswer, UDP hole punching, and Noise_XX handshake.
                let cfg_snap = host_config.read().map(|c| c.clone()).unwrap_or_default();
                prewarm.trigger(
                    session_id,
                    &from_device_id,
                    &cfg_snap,
                    Arc::clone(&injector),
                );
                let remote_profile =
                    profile.unwrap_or_else(|| PeerNetworkProfile::from_candidates(candidates));

                // Pre-punch remote candidates immediately at t=0ms so Host's NAT pinhole opens
                // before ConnectAnswer HTTP roundtrip or STUN refresh finishes.
                let pre_ping =
                    encode_packet(&PacketHeader::new(PacketType::Ping, session_id, 1), b"ICE");
                for c in &remote_profile.candidates {
                    let _ = sock.send_to(&pre_ping, c.addr).await;
                }

                let cached_hit = profile_cache.lock().ok().and_then(|g| {
                    g.as_ref().and_then(|c| {
                        let age = c.updated_at.elapsed();
                        (age < HOST_PROFILE_TTL && c.profile.public_ip.is_some())
                            .then(|| (c.profile.clone(), age))
                    })
                });

                let (my_profile, needs_bg_refresh, cache_label) = match cached_hit {
                    Some((cached, age)) => (cached, age >= HOST_PROFILE_BG_REFRESH, "cache"),
                    None => {
                        let mut stun_rx = stun_bcast_tx.subscribe();
                        let fresh = profile_nat_with_rx(&sock, stun_addr, Some(&mut stun_rx)).await;
                        if fresh.public_ip.is_some() {
                            if let Ok(mut g) = profile_cache.lock() {
                                *g = Some(CachedHostProfile {
                                    profile: fresh.clone(),
                                    updated_at: Instant::now(),
                                });
                            }
                        }
                        (fresh, false, "fresh")
                    }
                };
                info!(
                    "[PERF] Host NAT profile ({cache_label}) in {}ms: local={:?} (cands={}), remote={:?} (cands={})",
                    req_started.elapsed().as_millis(),
                    my_profile.nat_type,
                    my_profile.candidates.len(),
                    remote_profile.nat_type,
                    remote_profile.candidates.len()
                );

                // Start adaptive spray BEFORE awaiting the Supabase ConnectAnswer HTTP POST
                // so Host packets fly while the signaling answer is in transit.
                spawn_udp_spray(
                    Arc::clone(&sock),
                    session_id,
                    &my_profile,
                    &remote_profile,
                    Arc::clone(&active_session_id),
                    Arc::clone(&shutdown_flag),
                );

                let _ = client
                    .send(&SignalMsg::ConnectAnswer {
                        target_device_id: from_device_id,
                        session_id,
                        accepted: true,
                        candidates: my_profile.candidates.clone(),
                        noise_public_key_b64: host_pub_b64.clone(),
                        profile: Some(my_profile),
                    })
                    .await;
                info!(
                    "[PERF] Host IncomingConnect -> ConnectAnswer dispatched in {}ms (session={session_id})",
                    req_started.elapsed().as_millis()
                );

                if needs_bg_refresh {
                    spawn_profile_refresh(
                        Arc::clone(&sock),
                        stun_bcast_tx.clone(),
                        stun_addr,
                        Arc::clone(&profile_cache),
                        false,
                    );
                }
            }
            warn!("Signaling WebSocket closed; reconnecting in 3s...");
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    });

    Ok(handle)
}

fn spawn_profile_refresh(
    sock: Arc<UdpSocket>,
    stun_bcast_tx: broadcast::Sender<Vec<u8>>,
    stun_addr: std::net::SocketAddr,
    cache: SharedHostProfileCache,
    warm_upnp: bool,
) {
    tokio::spawn(async move {
        let upnp_mapped = if warm_upnp {
            warm_upnp_mapping(&sock, 3600).await
        } else {
            None
        };
        let mut stun_rx = stun_bcast_tx.subscribe();
        let mut profile = profile_nat_with_rx(&sock, stun_addr, Some(&mut stun_rx)).await;
        if let Some(upnp_addr) = upnp_mapped {
            if !profile.candidates.iter().any(|c| c.addr == upnp_addr) {
                profile.candidates.push(aether_nat::stun::IceCandidate {
                    addr: upnp_addr,
                    kind: aether_nat::stun::CandidateKind::UpnpMapped,
                    priority: 90,
                });
            }
        }
        if profile.public_ip.is_some() {
            if let Ok(mut g) = cache.lock() {
                *g = Some(CachedHostProfile {
                    profile,
                    updated_at: Instant::now(),
                });
            }
        }
    });
}

fn spawn_udp_spray(
    sock: Arc<UdpSocket>,
    session_id: u32,
    my_profile: &PeerNetworkProfile,
    remote_profile: &PeerNetworkProfile,
    active_session_id: Arc<AtomicU32>,
    shutdown_flag: Arc<AtomicBool>,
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
        const MAX_TICKS: u32 = 440; // ~8s at 18ms per tick
        const BATCH_SIZE: usize = 120;
        let mut cursor = 0usize;
        let mut interval = tokio::time::interval(Duration::from_millis(18));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        for tick in 0..MAX_TICKS {
            if shutdown_flag.load(Ordering::Relaxed)
                || active_session_id.load(Ordering::Relaxed) == session_id
            {
                info!("Host spray stopped early (session established) at tick={tick} session={session_id}");
                return;
            }
            interval.tick().await;
            if tick == 0 || tick.is_multiple_of(2) {
                for c in &primary_cands {
                    let _ = sock.send_to(&ping, c.addr).await;
                }
            }
            if !targets.is_empty() {
                let end = (cursor + BATCH_SIZE).min(targets.len());
                for &addr in &targets[cursor..end] {
                    let _ = sock.send_to(&ping, addr).await;
                }
                cursor = if end >= targets.len() { 0 } else { end };
            }
            if tick % 100 == 99 {
                info!(
                    "Host spray progress: session={session_id} tick={}/{MAX_TICKS} cursor={}/{}",
                    tick + 1,
                    cursor,
                    targets.len()
                );
            }
        }
        info!("Host spray finished (~8s) for session={session_id}");
    });
}
