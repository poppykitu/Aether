use crate::{ClientPermissions, HostConfig, VideoCodec};
use serde::{Deserialize, Serialize};

/// Network path used by an active streaming session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Route {
    Lan,
    P2p,
    Relay,
}

/// Reason a host streaming session ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    ClientDisconnected,
    Timeout,
    HostDisconnected,
    Preempted,
    CaptureError,
}

/// Named pipe path used for IPC between the `SYSTEM` host service and the desktop UI.
pub const HOST_PIPE_NAME: &str = r"\\.\pipe\AetherHostIpc";

/// Machine-wide service configuration persisted by the host service (e.g. in `%ProgramData%\Aether`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostServiceConfig {
    pub device_id: String,
    pub device_name: String,
    pub signal_url: String,
    pub stun_url: String,
    pub auth_token: Option<String>,
    pub host_config: HostConfig,
}

impl HostServiceConfig {
    pub fn default_path() -> std::path::PathBuf {
        if let Ok(pd) = std::env::var("ProgramData") {
            let trimmed = pd.trim();
            if !trimmed.is_empty() {
                return std::path::PathBuf::from(trimmed)
                    .join("Aether")
                    .join("service-config.json");
            }
        }
        std::path::PathBuf::from("aether-service-config.json")
    }

    pub fn load_from_file(path: &std::path::Path) -> Option<Self> {
        let raw = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&raw).ok()
    }

    pub fn save_to_file(&self, path: &std::path::Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(path, json)
    }
}

/// NDJSON events emitted by `aether-host` on stdout or Named Pipe for the desktop UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HostEvent {
    Ready {
        device_id: String,
        lan_pin: Option<String>,
    },
    ApprovalRequest {
        request_id: u64,
        from_device: String,
        from_user: String,
        perms: ClientPermissions,
    },
    SessionStarted {
        session_id: u32,
        peer: String,
        route: Route,
        codec: VideoCodec,
    },
    SessionStats {
        session_id: u32,
        fps: f32,
        bitrate_kbps: u32,
        rtt_ms: u32,
        loss_ppm: u32,
    },
    SessionEnded {
        session_id: u32,
        reason: EndReason,
    },
    Error {
        message: String,
    },
}

/// NDJSON commands sent from the desktop UI to `aether-host` on stdin.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HostCommand {
    Approval {
        request_id: u64,
        allow: bool,
        remember: bool,
    },
    Disconnect {
        session_id: u32,
        block: bool,
    },
    UpdateConfig {
        config: Box<HostConfig>,
    },
    UpdateServiceConfig {
        config: Box<HostServiceConfig>,
    },
    ReloadConfig,
    Shutdown,
}

const PIN_MARKER: &str = "|pin:";

/// Encodes an optional LAN PIN into the encrypted Noise_XX Message 3 (`HandshakeFin`) payload.
pub fn encode_pin_ready_tag(base_tag: &[u8], pin: Option<&str>) -> Vec<u8> {
    let mut out = base_tag.to_vec();
    if let Some(p) = pin.map(str::trim).filter(|s| !s.is_empty()) {
        out.extend_from_slice(PIN_MARKER.as_bytes());
        out.extend_from_slice(p.as_bytes());
    }
    out
}

/// Extracts an optional LAN PIN from a decrypted Noise_XX Message 3 (`HandshakeFin`) payload.
pub fn extract_pin_from_ready_tag(payload: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(payload).ok()?;
    let (_, pin) = text.rsplit_once(PIN_MARKER)?;
    let trimmed = pin.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_ipc_ndjson_roundtrip() {
        let ev = HostEvent::ApprovalRequest {
            request_id: 7,
            from_device: "pixel-9".into(),
            from_user: "guest-sub".into(),
            perms: ClientPermissions::VIEW_STREAM | ClientPermissions::GAMEPAD_INPUT,
        };
        let line = serde_json::to_string(&ev).unwrap();
        assert!(!line.contains('\n'));
        let decoded: HostEvent = serde_json::from_str(&line).unwrap();
        match decoded {
            HostEvent::ApprovalRequest {
                request_id,
                from_device,
                perms,
                ..
            } => {
                assert_eq!(request_id, 7);
                assert_eq!(from_device, "pixel-9");
                assert!(perms.contains(ClientPermissions::GAMEPAD_INPUT));
            }
            other => panic!("unexpected event: {other:?}"),
        }

        let cmd = HostCommand::Approval {
            request_id: 7,
            allow: true,
            remember: false,
        };
        let cmd_line = serde_json::to_string(&cmd).unwrap();
        let cmd_dec: HostCommand = serde_json::from_str(&cmd_line).unwrap();
        assert!(matches!(
            cmd_dec,
            HostCommand::Approval {
                request_id: 7,
                allow: true,
                remember: false
            }
        ));
    }

    #[test]
    fn pin_ready_tag_roundtrip() {
        let with_pin = encode_pin_ready_tag(b"aether-client-ready", Some("482910"));
        assert_eq!(extract_pin_from_ready_tag(&with_pin), Some("482910"));

        let without_pin = encode_pin_ready_tag(b"aether-client-ready", None);
        assert_eq!(extract_pin_from_ready_tag(&without_pin), None);
    }
}
