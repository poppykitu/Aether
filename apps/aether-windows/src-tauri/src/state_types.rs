use crate::platform::{default_device_id, default_device_mode, default_device_name};
use aether_nat::signaling_client::{DeviceRecord, InviteInfo};
use aether_proto::StreamSettings;
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

pub const DEFAULT_SIGNAL_URL: &str = "https://bwfoyyxgiqpsdjkfniml.supabase.co";
pub const DEFAULT_STUN_ADDR: &str = "stun.l.google.com:19302";
pub const DEFAULT_OAUTH_PORT: u16 = 48080;
pub const STATE_EVENT: &str = "aether://state-updated";

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push('%');
                out.push_str(&format!("{b:02X}"));
            }
        }
    }
    out
}

pub fn ui_control_device_id(host_device_id: &str) -> String {
    format!("{host_device_id}-ui")
}

pub fn ui_client_device_id(host_device_id: &str) -> String {
    format!("{host_device_id}-client")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveLoginQr {
    pub login_token: String,
    pub qr_payload: String,
    pub expires_at_unix: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivePairQr {
    pub pair_token: String,
    pub qr_payload: String,
    pub expires_at_unix: u64,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionStatsView {
    pub session_id: u32,
    pub fps: f32,
    pub bitrate_kbps: u32,
    pub rtt_ms: u32,
    pub loss_ppm: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientSessionView {
    pub target_device_id: String,
    pub target_device_name: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingApprovalView {
    pub request_id: u64,
    pub from_device: String,
    pub from_user: String,
    pub perms_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveSessionView {
    pub session_id: u32,
    pub peer: String,
    pub route: String,
    pub codec: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisplayInfo {
    pub index: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedConfig {
    pub signal_url: String,
    pub stun_url: String,
    pub device_id: String,
    pub device_name: String,
    pub saved_device_token: Option<String>,
    pub saved_user_email: Option<String>,
    pub saved_auth_mode: Option<String>,
    pub stream_settings: StreamSettings,
    #[serde(default = "default_true")]
    pub direct_lan_enabled: bool,
    #[serde(default)]
    pub trusted_devices: Vec<String>,
    #[serde(default = "default_true")]
    pub reject_when_busy: bool,
    #[serde(default = "default_true")]
    pub minimize_to_tray: bool,
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default)]
    pub auto_start_admin: bool,
    #[serde(default)]
    pub onboarding_system_prompted: bool,
    #[serde(default = "default_device_mode")]
    pub device_mode: String,
}

impl Default for PersistedConfig {
    fn default() -> Self {
        let name = default_device_name();
        let id = default_device_id(&name);
        Self {
            signal_url: std::env::var("AETHER_SIGNAL_URL")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| DEFAULT_SIGNAL_URL.to_string()),
            stun_url: std::env::var("AETHER_STUN_ADDR")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| DEFAULT_STUN_ADDR.to_string()),
            device_id: id,
            device_name: name,
            saved_device_token: None,
            saved_user_email: None,
            saved_auth_mode: None,
            stream_settings: StreamSettings::default(),
            direct_lan_enabled: true,
            trusted_devices: Vec::new(),
            reject_when_busy: true,
            minimize_to_tray: true,
            auto_start: false,
            auto_start_admin: false,
            onboarding_system_prompted: !cfg!(target_os = "windows"),
            device_mode: default_device_mode(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PendingOAuth {
    pub state: String,
    pub code_verifier: String,
    pub redirect_uri: String,
    pub signal_url: String,
    pub device_id: String,
    pub device_name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiStateSnapshot {
    pub signed_in: bool,
    pub auth_mode: String,
    pub user_sub: Option<String>,
    pub user_email: Option<String>,
    pub signal_url: String,
    pub stun_url: String,
    pub device_id: String,
    pub device_name: String,
    pub oauth_pending: bool,
    pub devices: Vec<DeviceRecord>,
    pub login_qr: Option<ActiveLoginQr>,
    pub login_qr_loading: bool,
    pub login_qr_error: Option<String>,
    pub pair_qr: Option<ActivePairQr>,
    pub last_invite_code: Option<String>,
    pub invites: Vec<InviteInfo>,
    pub last_error: Option<String>,
    pub stream_settings: StreamSettings,
    pub host_running: bool,
    pub host_lan_pin: Option<String>,
    pub direct_lan_enabled: bool,
    pub reject_when_busy: bool,
    pub minimize_to_tray: bool,
    pub auto_start: bool,
    pub auto_start_admin: bool,
    pub onboarding_system_prompted: bool,
    pub is_admin: bool,
    pub service_installed: bool,
    pub service_running: bool,
    pub trusted_devices: Vec<String>,
    pub pending_approval: Option<PendingApprovalView>,
    pub active_session: Option<ActiveSessionView>,
    pub session_stats: Option<SessionStatsView>,
    pub device_mode: String,
    pub client_session: Option<ClientSessionView>,
    pub logs: Vec<String>,
}
