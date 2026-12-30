use crate::platform;
use crate::state_types::{
    unix_now, ActiveLoginQr, ActivePairQr, ActiveSessionView, ClientSessionView,
    PendingApprovalView, PendingOAuth, PersistedConfig, SessionStatsView, UiStateSnapshot,
};
use aether_nat::signaling_client::{DeviceRecord, InviteInfo, SignalMsg};
use aether_proto::{HostCommand, StreamSettings};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{atomic::AtomicBool, Arc},
};
use tokio::sync::{mpsc, oneshot};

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
        let mut st = Self {
            signed_in: false,
            auth_mode: "none".to_string(),
            user_sub: None,
            user_email: cfg.saved_user_email,
            signal_url: cfg.signal_url,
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
        for line in crate::file_logger::load_recent_lines(200) {
            st.logs.push_back(line);
        }
        st.log(format!(
            "--- Phiên mới ({}) --- {}",
            unix_now(),
            platform::init_log_message()
        ));
        st
    }

    pub fn log(&mut self, msg: impl Into<String>) {
        let now = unix_now() % 86400;
        let line = format!(
            "[{:02}:{:02}:{:02}] {}",
            now / 3600,
            (now % 3600) / 60,
            now % 60,
            msg.into()
        );
        if self.logs.len() >= 500 {
            self.logs.pop_front();
        }
        crate::file_logger::append_line(&line);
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
            service_installed: platform::is_service_installed(),
            service_running: platform::is_service_running(),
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
            saved_auth_mode: self.signed_in.then(|| self.auth_mode.clone()),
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
        self.stop_client_process();
        self.stop_host_process();
    }
}
