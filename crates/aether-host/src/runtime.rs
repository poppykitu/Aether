#[cfg(target_os = "windows")]
use crate::ipc::spawn_command_handler;
use crate::ipc::HostEventSink;
#[cfg(target_os = "windows")]
use crate::security::{ApprovalGate, LanPinGate};
#[cfg(target_os = "windows")]
use crate::session::{perform_host_handshake, run_session, HandshakeOutcome};
#[cfg(target_os = "windows")]
use crate::signaling::{spawn_signaling_task, PendingAuthMap};
use crate::signaling::SignalingEndpointConfig;
#[cfg(target_os = "windows")]
use aether_nat::mdns::{send_lan_beacon, LanBeacon};
#[cfg(target_os = "windows")]
use aether_nat::stun::is_stun_binding_response;
#[cfg(target_os = "windows")]
use aether_nat::tune_low_latency_udp_socket;
#[cfg(target_os = "windows")]
use aether_proto::{
    encode_packet, PacketHeader, PacketType,
};
use aether_proto::{HostCommand, HostConfig, HostEvent};
#[cfg(target_os = "windows")]
use aether_win_native::InputInjector;
#[cfg(target_os = "windows")]
use base64::{engine::general_purpose::STANDARD as B64, Engine};
#[cfg(target_os = "windows")]
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::PathBuf;
#[cfg(target_os = "windows")]
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
#[cfg(target_os = "windows")]
use std::sync::{Arc, Mutex, RwLock};
#[cfg(target_os = "windows")]
use std::time::Duration;
#[cfg(target_os = "windows")]
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
#[cfg(target_os = "windows")]
use tracing::info;

/// Options for running the Aether host service (either in-process inside `aether-windows` or CLI).
#[derive(Debug, Clone)]
pub struct HostRuntimeOptions {
    pub bind_addr: SocketAddr,
    pub device_id: String,
    pub device_name: String,
    pub signaling: Option<SignalingEndpointConfig>,
    pub config_path: Option<PathBuf>,
    pub initial_config: HostConfig,
}

#[cfg(target_os = "windows")]
fn build_lan_pin_gate(cfg: &HostConfig) -> LanPinGate {
    let pin = cfg
        .lan_pin
        .clone()
        .filter(|s| s.len() == 6 && s.chars().all(|c| c.is_ascii_digit()))
        .unwrap_or_else(|| format!("{:06}", rand::random::<u32>() % 1_000_000));
    LanPinGate::new(cfg.direct_lan_enabled, pin)
}

#[cfg(not(target_os = "windows"))]
pub async fn run_host(
    _opts: HostRuntimeOptions,
    sink: HostEventSink,
    _cmd_rx: mpsc::UnboundedReceiver<HostCommand>,
) -> anyhow::Result<()> {
    let msg = "Aether Host is not supported on this OS yet; use Client mode to connect to a Windows host.";
    sink(HostEvent::Error {
        message: msg.to_string(),
    });
    anyhow::bail!("{msg}");
}

/// Runs the Aether Windows host loop until `HostCommand::Shutdown` or channel close.
#[cfg(target_os = "windows")]
pub async fn run_host(
    opts: HostRuntimeOptions,
    sink: HostEventSink,
    cmd_rx: mpsc::UnboundedReceiver<HostCommand>,
) -> anyhow::Result<()> {
    aether_win_native::recover_orphaned_tablet_mode();
    let std_sock = std::net::UdpSocket::bind(opts.bind_addr)?;
    std_sock.set_nonblocking(true)?;
    tune_low_latency_udp_socket(&std_sock, 4 * 1024 * 1024, 4 * 1024 * 1024);
    let sock = Arc::new(UdpSocket::from_std(std_sock)?);
    info!("aether-host listening on {}", opts.bind_addr);

    let shutdown_flag = Arc::new(AtomicBool::new(false));
    let beacon = LanBeacon::new(
        opts.device_id.clone(),
        opts.device_name.clone(),
        opts.bind_addr.port(),
    );
    let beacon_shutdown = Arc::clone(&shutdown_flag);
    let beacon_task = tokio::spawn(async move {
        while !beacon_shutdown.load(Ordering::Relaxed) {
            let _ = send_lan_beacon(&beacon).await;
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });

    let injector = Arc::new(
        InputInjector::init()
            .map_err(|rc| anyhow::anyhow!("aether_input_init failed (rc={rc})"))?,
    );
    let host_kp = crate::keypair_store::load_or_create_host_keypair(opts.config_path.as_deref())?;
    let host_pub_b64 = B64.encode(&host_kp.public);
    let (stun_bcast_tx, _) = tokio::sync::broadcast::channel::<Vec<u8>>(32);
    let pending_auths: PendingAuthMap = Arc::new(Mutex::new(HashMap::new()));

    let trusted: HashSet<String> = opts
        .initial_config
        .trusted_devices
        .iter()
        .cloned()
        .collect();
    let blocked: HashSet<String> = opts
        .initial_config
        .blocked_devices
        .iter()
        .cloned()
        .collect();
    let approval_gate = Arc::new(ApprovalGate::new(trusted.clone()));
    approval_gate.replace_devices(trusted, blocked);

    let lan_pin_gate = Arc::new(Mutex::new(build_lan_pin_gate(&opts.initial_config)));
    let host_config = Arc::new(RwLock::new(opts.initial_config));
    let disconnect_session_id = Arc::new(AtomicU32::new(0));
    let active_session_id = Arc::new(AtomicU32::new(0));

    let cmd_task = spawn_command_handler(
        opts.device_id.clone(),
        opts.config_path,
        cmd_rx,
        Arc::clone(&sink),
        Arc::clone(&host_config),
        Arc::clone(&lan_pin_gate),
        Arc::clone(&approval_gate),
        Arc::clone(&disconnect_session_id),
        Arc::clone(&shutdown_flag),
    );

    let lan_pin_display = lan_pin_gate
        .lock()
        .ok()
        .and_then(|g| g.is_enabled().then(|| g.pin().to_string()));
    sink(HostEvent::Ready {
        device_id: opts.device_id,
        lan_pin: lan_pin_display,
    });

    let signaling_task = if let Some(endpoint) = opts.signaling {
        Some(spawn_signaling_task(
            Arc::clone(&sock),
            stun_bcast_tx.clone(),
            host_pub_b64,
            Arc::clone(&pending_auths),
            Arc::clone(&approval_gate),
            Arc::clone(&host_config),
            Arc::clone(&active_session_id),
            Arc::clone(&shutdown_flag),
            Arc::clone(&sink),
            endpoint,
        )?)
    } else {
        None
    };

    let mut buf = vec![0u8; 65536];
    let mut pending_handshake: Option<(Vec<u8>, SocketAddr)> = None;

    while !shutdown_flag.load(Ordering::Relaxed) {
        let (len, peer) = if let Some((pkt, p)) = pending_handshake.take() {
            let n = pkt.len().min(buf.len());
            buf[..n].copy_from_slice(&pkt[..n]);
            (n, p)
        } else {
            match tokio::time::timeout(Duration::from_millis(250), sock.recv_from(&mut buf)).await {
                Ok(res) => res?,
                Err(_) => continue,
            }
        };
        if is_stun_binding_response(&buf[..len]) {
            let _ = stun_bcast_tx.send(buf[..len].to_vec());
            continue;
        }
        let Ok((hdr, payload)) = PacketHeader::decode(&buf[..len]) else {
            continue;
        };
        if hdr.packet_type == PacketType::Ping {
            let pong = encode_packet(
                &PacketHeader::new(PacketType::Pong, hdr.session_id, hdr.sequence),
                b"ICE",
            );
            let _ = sock.send_to(&pong, peer).await;
            continue;
        }
        if hdr.packet_type != PacketType::HandshakeInit {
            continue;
        }
        let init_payload = payload.to_vec();
        info!(
            "Incoming Aether HandshakeInit from {peer} (session={}, payload={}B)",
            hdr.session_id,
            init_payload.len()
        );

        match perform_host_handshake(
            &sock,
            &host_kp,
            hdr.session_id,
            peer,
            &init_payload,
            &pending_auths,
            &lan_pin_gate,
            &mut buf,
        )
        .await?
        {
            HandshakeOutcome::Established(sess) => {
                pending_handshake = run_session(
                    Arc::clone(&sock),
                    Arc::clone(&injector),
                    sess,
                    &stun_bcast_tx,
                    &disconnect_session_id,
                    &active_session_id,
                    &shutdown_flag,
                    &host_config,
                    &sink,
                    &mut buf,
                )
                .await;
                info!("Session ended; waiting for next Aether client...");
            }
            HandshakeOutcome::Preempted(pkt, p) => {
                pending_handshake = Some((pkt, p));
            }
            HandshakeOutcome::Failed => {}
        }
    }

    shutdown_flag.store(true, Ordering::SeqCst);
    beacon_task.abort();
    cmd_task.abort();
    if let Some(t) = signaling_task {
        t.abort();
    }
    Ok(())
}
