use aether_host::{channel_sink, run_host, HostRuntimeOptions, SignalingEndpointConfig};
use aether_nat::signaling_client::{DeviceRecord, InviteInfo, SignalMsg};
use aether_proto::{HostCommand, HostConfig, HostEvent, StreamSettings};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{mpsc, oneshot, watch, Mutex};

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

pub fn default_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Aether-Windows-Host".to_string())
}

pub fn default_device_id(name: &str) -> String {
    let slug: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "aether-win-host".to_string()
    } else {
        format!("win-{}", &trimmed[..trimmed.len().min(24)])
    }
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

fn default_device_mode() -> String {
    "both".to_string()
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
            onboarding_system_prompted: false,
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

pub fn ui_control_device_id(host_device_id: &str) -> String {
    format!("{host_device_id}-ui")
}

pub fn ui_client_device_id(host_device_id: &str) -> String {
    format!("{host_device_id}-client")
}

pub struct InnerState {
    pub signed_in: bool,
    pub auth_mode: String,
    pub user_sub: Option<String>,
    pub user_email: Option<String>,
    pub signal_url: String,
    pub stun_url: String,
    pub device_id: String,
    pub device_name: String,
    pub saved_device_token: Option<String>,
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
    pub trusted_devices: Vec<String>,
    pub pending_approval: Option<PendingApprovalView>,
    pub active_session: Option<ActiveSessionView>,
    pub session_stats: Option<SessionStatsView>,
    pub device_mode: String,
    pub client_session: Option<ClientSessionView>,
    pub logs: VecDeque<String>,
    pub signal_tx: Option<mpsc::UnboundedSender<SignalMsg>>,
    pub signal_cancel: Option<watch::Sender<bool>>,
    pub active_auth_token: Option<String>,
    pub ui_focused: bool,
    pub focus_gen: u64,
    pub login_ws_cancel: Option<oneshot::Sender<()>>,
    pub pending_oauth: Option<PendingOAuth>,
    pub oauth_shutdown: Option<oneshot::Sender<()>>,
    pub host_cmd_tx: Option<mpsc::UnboundedSender<HostCommand>>,
    pub host_thread: Option<std::thread::JoinHandle<()>>,
    pub host_auth_token: Option<String>,
    pub service_pipe_active: bool,
    pub client_stop: Option<Arc<AtomicBool>>,
    pub client_thread: Option<std::thread::JoinHandle<()>>,
    pub config_path: Option<PathBuf>,
}

impl InnerState {
    pub fn from_config(cfg: PersistedConfig, config_path: Option<PathBuf>) -> Self {
        let raw_signal = cfg.signal_url.trim();
        let migrated_signal = if raw_signal.is_empty() || raw_signal.contains(".run.app") {
            DEFAULT_SIGNAL_URL.to_string()
        } else {
            raw_signal.to_string()
        };
        let signal_migrated = migrated_signal != cfg.signal_url;
        let mut st = Self {
            signed_in: false,
            auth_mode: "none".to_string(),
            user_sub: None,
            user_email: cfg.saved_user_email,
            signal_url: migrated_signal,
            stun_url: cfg.stun_url,
            device_id: cfg.device_id,
            device_name: cfg.device_name,
            saved_device_token: cfg.saved_device_token,
            oauth_pending: false,
            devices: Vec::new(),
            login_qr: None,
            login_qr_loading: false,
            login_qr_error: None,
            pair_qr: None,
            last_invite_code: None,
            invites: Vec::new(),
            last_error: None,
            stream_settings: cfg.stream_settings,
            host_running: false,
            host_lan_pin: None,
            direct_lan_enabled: cfg.direct_lan_enabled,
            reject_when_busy: cfg.reject_when_busy,
            minimize_to_tray: cfg.minimize_to_tray,
            auto_start: crate::autostart::is_auto_start_enabled(),
            auto_start_admin: crate::autostart::is_auto_start_admin_enabled(),
            onboarding_system_prompted: cfg.onboarding_system_prompted,
            trusted_devices: cfg.trusted_devices,
            pending_approval: None,
            active_session: None,
            session_stats: None,
            device_mode: cfg.device_mode,
            client_session: None,
            logs: VecDeque::new(),
            signal_tx: None,
            signal_cancel: None,
            active_auth_token: None,
            ui_focused: true,
            focus_gen: 0,
            login_ws_cancel: None,
            pending_oauth: None,
            oauth_shutdown: None,
            host_cmd_tx: None,
            host_thread: None,
            host_auth_token: None,
            service_pipe_active: false,
            client_stop: None,
            client_thread: None,
            config_path,
        };
        if signal_migrated {
            st.persist();
            st.log("Đã tự động chuyển Signaling URL cũ sang máy chủ Supabase mới");
        }
        st.log("Aether Windows (Tauri v2) khởi tạo sẵn sàng");
        st
    }

    pub fn close_ui_realtime(&mut self, reason: &str) {
        self.signal_tx = None;
        if let Some(cancel) = self.signal_cancel.take() {
            let _ = cancel.send(true);
        }
        if !reason.is_empty() {
            self.log(reason);
        }
    }

    pub fn stop_host_process(&mut self) {
        if let Some(tx) = self.host_cmd_tx.take() {
            if !self.service_pipe_active {
                let _ = tx.send(HostCommand::Shutdown);
            }
        }
        if let Some(handle) = self.host_thread.take() {
            let _ = handle.join();
            self.log("Đã dừng dịch vụ Aether Host");
        }
        self.service_pipe_active = false;
        self.host_auth_token = None;
        self.host_running = false;
        self.host_lan_pin = None;
        self.active_session = None;
        self.session_stats = None;
        self.pending_approval = None;
    }

    pub fn send_host_command(&mut self, cmd: HostCommand) -> bool {
        if let Some(ref tx) = self.host_cmd_tx {
            return tx.send(cmd).is_ok();
        }
        false
    }

    pub fn stop_client_process(&mut self) {
        if let Some(stop) = self.client_stop.take() {
            stop.store(true, Ordering::SeqCst);
        }
        if let Some(handle) = self.client_thread.take() {
            let _ = handle.join();
            self.log("Đã ngắt kết nối PC Client");
        }
        self.client_session = None;
    }

    pub fn build_host_config(&self) -> HostConfig {
        HostConfig {
            direct_lan_enabled: self.direct_lan_enabled,
            lan_pin: self.host_lan_pin.clone(),
            trusted_devices: self.trusted_devices.clone(),
            blocked_devices: Vec::new(),
            reject_when_busy: self.reject_when_busy,
            stream_settings: self.stream_settings.clone(),
        }
    }

    pub fn ensure_host_process(
        &mut self,
        auth_token: &str,
    ) -> Option<mpsc::UnboundedReceiver<HostEvent>> {
        if self.device_mode == "client" {
            self.stop_host_process();
            return None;
        }

        if aether_host::win_service::is_service_running() {
            let svc_cfg = aether_proto::HostServiceConfig {
                device_id: self.device_id.clone(),
                device_name: self.device_name.clone(),
                signal_url: self.signal_url.clone(),
                stun_url: self.stun_url.clone(),
                auth_token: Some(auth_token.to_string()),
                host_config: self.build_host_config(),
            };
            if self.service_pipe_active {
                if let Some(ref tx) = self.host_cmd_tx {
                    if !tx.is_closed() {
                        if self.host_auth_token.as_deref() != Some(auth_token) {
                            let _ = tx.send(HostCommand::UpdateServiceConfig {
                                config: Box::new(svc_cfg),
                            });
                            self.host_auth_token = Some(auth_token.to_string());
                        }
                        return None;
                    }
                }
            }
            self.stop_host_process();
            let (ev_tx, ev_rx) = mpsc::unbounded_channel();
            let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
            crate::host_ipc::spawn_service_pipe_client(ev_tx, cmd_rx);
            let _ = cmd_tx.send(HostCommand::UpdateServiceConfig {
                config: Box::new(svc_cfg),
            });
            self.log("Đã kết nối tới AetherService (SYSTEM)");
            self.host_cmd_tx = Some(cmd_tx);
            self.host_auth_token = Some(auth_token.to_string());
            self.service_pipe_active = true;
            self.host_running = true;
            return Some(ev_rx);
        }

        if let Some(ref handle) = self.host_thread {
            if !handle.is_finished() && self.host_cmd_tx.is_some() {
                if self.host_auth_token.as_deref() == Some(auth_token) {
                    return None;
                }
                // Token changed (e.g., user re-logged-in): restart Host so signaling uses the fresh token
                self.stop_host_process();
            } else {
                self.host_thread = None;
                self.host_cmd_tx = None;
                self.host_auth_token = None;
                self.host_running = false;
            }
        }

        let Ok(bind_addr) = "0.0.0.0:48000".parse() else {
            return None;
        };
        let (ev_tx, ev_rx) = mpsc::unbounded_channel();
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();

        let opts = HostRuntimeOptions {
            bind_addr,
            device_id: self.device_id.clone(),
            device_name: self.device_name.clone(),
            signaling: Some(SignalingEndpointConfig {
                signal_url: self.signal_url.clone(),
                stun_addr: self.stun_url.clone(),
                auth_token: auth_token.to_string(),
                device_id: self.device_id.clone(),
                device_name: self.device_name.clone(),
            }),
            config_path: None,
            initial_config: self.build_host_config(),
        };

        let sink = channel_sink(ev_tx.clone());
        match std::thread::Builder::new()
            .name("aether-host-inproc".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                else {
                    let _ = ev_tx.send(HostEvent::Error {
                        message: "Không thể khởi tạo Tokio runtime cho Host".into(),
                    });
                    return;
                };
                if let Err(e) = rt.block_on(run_host(opts, sink, cmd_rx)) {
                    let _ = ev_tx.send(HostEvent::Error {
                        message: format!("Host dừng đột ngột: {e:#}"),
                    });
                }
            }) {
            Ok(handle) => {
                self.log("Đã khởi chạy Aether Host (tích hợp trong cùng tiến trình)");
                self.host_cmd_tx = Some(cmd_tx);
                self.host_thread = Some(handle);
                self.host_auth_token = Some(auth_token.to_string());
                self.host_running = true;
                Some(ev_rx)
            }
            Err(e) => {
                self.log(format!("Không thể khởi chạy Aether Host: {e}"));
                None
            }
        }
    }

    pub fn log(&mut self, msg: impl Into<String>) {
        let now = unix_now() % 86400;
        let h = now / 3600;
        let m = (now % 3600) / 60;
        let s = now % 60;
        let line = format!("[{h:02}:{m:02}:{s:02}] {}", msg.into());
        if self.logs.len() >= 150 {
            self.logs.pop_front();
        }
        self.logs.push_back(line);
    }

    pub fn snapshot(&self) -> UiStateSnapshot {
        UiStateSnapshot {
            signed_in: self.signed_in,
            auth_mode: self.auth_mode.clone(),
            user_sub: self.user_sub.clone(),
            user_email: self.user_email.clone(),
            signal_url: self.signal_url.clone(),
            stun_url: self.stun_url.clone(),
            device_id: self.device_id.clone(),
            device_name: self.device_name.clone(),
            oauth_pending: self.oauth_pending,
            devices: self.devices.clone(),
            login_qr: self.login_qr.clone(),
            login_qr_loading: self.login_qr_loading,
            login_qr_error: self.login_qr_error.clone(),
            pair_qr: self.pair_qr.clone(),
            last_invite_code: self.last_invite_code.clone(),
            invites: self.invites.clone(),
            last_error: self.last_error.clone(),
            stream_settings: self.stream_settings.clone(),
            host_running: self.host_running,
            host_lan_pin: self.host_lan_pin.clone(),
            direct_lan_enabled: self.direct_lan_enabled,
            reject_when_busy: self.reject_when_busy,
            minimize_to_tray: self.minimize_to_tray,
            auto_start: self.auto_start,
            auto_start_admin: self.auto_start_admin,
            onboarding_system_prompted: self.onboarding_system_prompted,
            is_admin: crate::autostart::is_process_elevated(),
            service_installed: aether_host::win_service::is_service_installed(),
            service_running: aether_host::win_service::is_service_running(),
            trusted_devices: self.trusted_devices.clone(),
            pending_approval: self.pending_approval.clone(),
            active_session: self.active_session.clone(),
            session_stats: self.session_stats.clone(),
            device_mode: self.device_mode.clone(),
            client_session: self.client_session.clone(),
            logs: self.logs.iter().cloned().collect(),
        }
    }

    pub fn to_persisted(&self) -> PersistedConfig {
        PersistedConfig {
            signal_url: self.signal_url.clone(),
            stun_url: self.stun_url.clone(),
            device_id: self.device_id.clone(),
            device_name: self.device_name.clone(),
            saved_device_token: self.saved_device_token.clone(),
            saved_user_email: self.user_email.clone(),
            saved_auth_mode: if self.signed_in {
                Some(self.auth_mode.clone())
            } else {
                None
            },
            stream_settings: self.stream_settings.clone(),
            direct_lan_enabled: self.direct_lan_enabled,
            trusted_devices: self.trusted_devices.clone(),
            reject_when_busy: self.reject_when_busy,
            minimize_to_tray: self.minimize_to_tray,
            auto_start: self.auto_start,
            auto_start_admin: self.auto_start_admin,
            onboarding_system_prompted: self.onboarding_system_prompted,
            device_mode: self.device_mode.clone(),
        }
    }

    pub fn sync_host_config(&mut self) {
        let cfg = self.build_host_config();
        self.send_host_command(HostCommand::UpdateConfig {
            config: Box::new(cfg),
        });
    }

    pub fn persist(&self) {
        if let Some(ref path) = self.config_path {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(json) = serde_json::to_string_pretty(&self.to_persisted()) {
                let _ = std::fs::write(path, json);
            }
        }
    }
}

impl Drop for InnerState {
    fn drop(&mut self) {
        self.close_ui_realtime("");
        self.stop_client_process();
        self.stop_host_process();
    }
}

#[derive(Clone)]
pub struct AppState {
    pub inner: Arc<Mutex<InnerState>>,
    pub http: reqwest::Client,
}

impl AppState {
    pub fn load_for_app(app: &AppHandle) -> Self {
        let config_path = app
            .path()
            .app_data_dir()
            .ok()
            .map(|dir| dir.join("aether-config.json"));

        let cfg = config_path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|txt| serde_json::from_str::<PersistedConfig>(&txt).ok())
            .unwrap_or_default();

        Self {
            inner: Arc::new(Mutex::new(InnerState::from_config(cfg, config_path))),
            http: reqwest::Client::new(),
        }
    }

    pub async fn emit_state(&self, app: &AppHandle) {
        let snap = self.inner.lock().await.snapshot();
        let _ = app.emit(STATE_EVENT, snap);
    }
}
