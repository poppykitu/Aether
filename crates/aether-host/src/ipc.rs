use crate::security::{ApprovalDecision, ApprovalGate, LanPinGate};
use aether_proto::{HostCommand, HostConfig, HostEvent};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tokio::sync::mpsc;
use tracing::{info, warn};

pub type HostEventSink = Arc<dyn Fn(HostEvent) + Send + Sync>;

/// Event sink that forwards [`HostEvent`] into an in-process Tokio channel.
pub fn channel_sink(tx: mpsc::UnboundedSender<HostEvent>) -> HostEventSink {
    Arc::new(move |ev| {
        let _ = tx.send(ev);
    })
}

/// Event sink that prints NDJSON [`HostEvent`] lines to stdout (for standalone CLI mode).
pub fn stdout_sink() -> HostEventSink {
    let lock = Mutex::new(());
    Arc::new(move |ev| {
        use std::io::Write;
        let Ok(line) = serde_json::to_string(&ev) else {
            return;
        };
        if let Ok(_guard) = lock.lock() {
            let mut out = std::io::stdout().lock();
            let _ = writeln!(out, "{line}");
            let _ = out.flush();
        }
    })
}

/// Applies a [`HostConfig`] snapshot into the live security gates and config store.
pub fn apply_host_config(
    cfg: HostConfig,
    host_config: &RwLock<HostConfig>,
    lan_pin_gate: &Mutex<LanPinGate>,
    approval_gate: &ApprovalGate,
) -> Option<String> {
    let trusted: HashSet<String> = cfg.trusted_devices.iter().cloned().collect();
    let blocked: HashSet<String> = cfg.blocked_devices.iter().cloned().collect();
    approval_gate.replace_devices(trusted, blocked);

    let lan_pin_display = if let Ok(mut gate) = lan_pin_gate.lock() {
        gate.set_enabled(cfg.direct_lan_enabled);
        if let Some(ref pin) = cfg.lan_pin {
            gate.set_pin(pin.clone());
        }
        gate.is_enabled().then(|| gate.pin().to_string())
    } else {
        None
    };

    if let Ok(mut guard) = host_config.write() {
        *guard = cfg;
    }
    lan_pin_display
}

/// Processes commands received over the in-process channel and updates host state cleanly.
#[allow(clippy::too_many_arguments)]
pub fn spawn_command_handler(
    device_id: String,
    config_path: Option<PathBuf>,
    mut cmd_rx: mpsc::UnboundedReceiver<HostCommand>,
    sink: HostEventSink,
    host_config: Arc<RwLock<HostConfig>>,
    lan_pin_gate: Arc<Mutex<LanPinGate>>,
    approval_gate: Arc<ApprovalGate>,
    disconnect_session_id: Arc<AtomicU32>,
    shutdown_flag: Arc<AtomicBool>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        while let Some(cmd) = cmd_rx.recv().await {
            match cmd {
                HostCommand::Approval {
                    request_id,
                    allow,
                    remember,
                } => {
                    info!("Host Approval: request_id={request_id}, allow={allow}, remember={remember}");
                    approval_gate.resolve(request_id, ApprovalDecision { allow, remember });
                }
                HostCommand::Disconnect { session_id, .. } => {
                    info!("Host Disconnect requested for session={session_id}");
                    disconnect_session_id.store(session_id, Ordering::SeqCst);
                }
                HostCommand::UpdateConfig { config } => {
                    let lan_pin =
                        apply_host_config(*config, &host_config, &lan_pin_gate, &approval_gate);
                    info!("Host UpdateConfig applied in-process");
                    sink(HostEvent::Ready {
                        device_id: device_id.clone(),
                        lan_pin,
                    });
                }
                HostCommand::UpdateServiceConfig { config } => {
                    let lan_pin = apply_host_config(
                        config.host_config,
                        &host_config,
                        &lan_pin_gate,
                        &approval_gate,
                    );
                    sink(HostEvent::Ready {
                        device_id: device_id.clone(),
                        lan_pin,
                    });
                }
                HostCommand::ReloadConfig => {
                    if let Some(ref path) = config_path {
                        if let Some(cfg) = HostConfig::load_from_file(path) {
                            let lan_pin =
                                apply_host_config(cfg, &host_config, &lan_pin_gate, &approval_gate);
                            info!("Host ReloadConfig applied from {}", path.display());
                            sink(HostEvent::Ready {
                                device_id: device_id.clone(),
                                lan_pin,
                            });
                        } else {
                            warn!("Host ReloadConfig failed to parse {}", path.display());
                        }
                    }
                }
                HostCommand::Shutdown => {
                    info!("Host Shutdown received; stopping host loop");
                    shutdown_flag.store(true, Ordering::SeqCst);
                    break;
                }
            }
        }
        shutdown_flag.store(true, Ordering::SeqCst);
    })
}
