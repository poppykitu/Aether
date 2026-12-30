use aether_host::{run_host, stdout_sink, HostRuntimeOptions, SignalingEndpointConfig};
use aether_proto::{HostCommand, HostConfig};
use std::io::BufRead;
use std::net::SocketAddr;
use std::path::PathBuf;
use tokio::sync::mpsc;
use tracing::warn;

fn load_initial_host_config() -> (Option<PathBuf>, HostConfig) {
    let config_path = std::env::var("AETHER_HOST_CONFIG")
        .ok()
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty());
    let mut cfg = config_path
        .as_deref()
        .and_then(HostConfig::load_from_file)
        .unwrap_or_default();

    if let Ok(v) = std::env::var("AETHER_DIRECT_LAN_ENABLED") {
        cfg.direct_lan_enabled = v != "0" && !v.eq_ignore_ascii_case("false");
    }
    if let Ok(pin) = std::env::var("AETHER_LAN_PIN") {
        let trimmed = pin.trim().to_string();
        if trimmed.len() == 6 && trimmed.chars().all(|c| c.is_ascii_digit()) {
            cfg.lan_pin = Some(trimmed);
        }
    }
    if cfg.trusted_devices.is_empty() {
        if let Ok(raw) = std::env::var("AETHER_TRUSTED_DEVICES") {
            cfg.trusted_devices = raw
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
    }
    (config_path, cfg)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()))
        .init();

    let bind_addr: SocketAddr = std::env::var("AETHER_HOST_ADDR")
        .unwrap_or_else(|_| "0.0.0.0:48000".into())
        .parse()?;
    let device_id = std::env::var("AETHER_DEVICE_ID").unwrap_or_else(|_| "aether-win-host".into());
    let device_name = std::env::var("AETHER_DEVICE_NAME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Aether-Windows-Host".into());
    let signaling =
        std::env::var("AETHER_SIGNAL_URL")
            .ok()
            .map(|signal_url| SignalingEndpointConfig {
                signal_url,
                stun_addr: std::env::var("AETHER_STUN_ADDR")
                    .unwrap_or_else(|_| "stun.l.google.com:19302".into()),
                auth_token: std::env::var("AETHER_GOOGLE_TOKEN")
                    .unwrap_or_else(|_| "dev:owner".into()),
                device_id: device_id.clone(),
                device_name: device_name.clone(),
            });
    let (config_path, initial_config) = load_initial_host_config();

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    std::thread::Builder::new()
        .name("aether-host-stdin".into())
        .spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                match serde_json::from_str::<HostCommand>(trimmed) {
                    Ok(cmd) => {
                        let is_shutdown = matches!(cmd, HostCommand::Shutdown);
                        if cmd_tx.send(cmd).is_err() || is_shutdown {
                            break;
                        }
                    }
                    Err(e) => warn!("Ignoring invalid HostCommand JSON: {e}"),
                }
            }
        })
        .ok();

    run_host(
        HostRuntimeOptions {
            bind_addr,
            device_id,
            device_name,
            signaling,
            config_path,
            initial_config,
        },
        stdout_sink(),
        cmd_rx,
    )
    .await
}
