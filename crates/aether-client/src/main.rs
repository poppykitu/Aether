use aether_client::ClientConfig;
use aether_client_core::ConnectTarget;
use std::time::Duration;

fn init_logging() {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()))
        .init();
}

#[cfg(target_os = "macos")]
fn main() -> anyhow::Result<()> {
    init_logging();
    let cfg = config_from_env_and_args();
    aether_client::mac_runner::run_client_macos(cfg)
}

#[cfg(not(target_os = "macos"))]
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_logging();
    let cfg = config_from_env_and_args();
    aether_client::run_client(cfg).await
}

fn config_from_env_and_args() -> ClientConfig {
    let signal_arg = std::env::args()
        .nth(1)
        .filter(|s| s.starts_with("ws://") || s.starts_with("wss://"))
        .ok_or(())
        .or_else(|_| std::env::var("AETHER_SIGNAL_URL").map_err(|_| ()));

    let default_id = if cfg!(target_os = "macos") {
        "aether-mac-client"
    } else {
        "aether-win-client"
    };
    let default_name = if cfg!(target_os = "macos") {
        "Aether-macOS-Client"
    } else {
        "Aether-Windows-Client"
    };

    let target = if let Ok(signal_url) = signal_arg {
        let stun_addr =
            std::env::var("AETHER_STUN_ADDR").unwrap_or_else(|_| "stun.l.google.com:19302".into());
        let auth_token =
            std::env::var("AETHER_GOOGLE_TOKEN").unwrap_or_else(|_| "dev:owner".into());
        let device_id = std::env::var("AETHER_DEVICE_ID").unwrap_or_else(|_| default_id.into());
        let target_device_id =
            std::env::var("AETHER_TARGET_DEVICE").unwrap_or_else(|_| "aether-win-host".into());
        let invite_code = std::env::var("AETHER_INVITE_CODE").ok();
        ConnectTarget::Signaling {
            signal_url,
            stun_addr,
            auth_token,
            device_id,
            device_name: std::env::var("AETHER_DEVICE_NAME")
                .unwrap_or_else(|_| default_name.into()),
            target_device_id,
            invite_code,
        }
    } else {
        match std::env::args().nth(1) {
            Some(addr) => ConnectTarget::Direct { addr },
            None => ConnectTarget::LanDiscover {
                timeout: Duration::from_secs(10),
            },
        }
    };

    ClientConfig {
        target,
        max_fps: std::env::var("AETHER_MAX_FPS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(120),
        codec_pref: std::env::var("AETHER_CODEC").unwrap_or_else(|_| "auto".into()),
        resolution: std::env::var("AETHER_RESOLUTION").unwrap_or_else(|_| "native".into()),
        use_vdd: std::env::var("AETHER_USE_VDD")
            .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
            .unwrap_or(true),
        lan_pin: std::env::var("AETHER_LAN_PIN").ok(),
        window_title: std::env::var("AETHER_WINDOW_TITLE")
            .unwrap_or_else(|_| "Aether Stream".into()),
        ..ClientConfig::default()
    }
}
