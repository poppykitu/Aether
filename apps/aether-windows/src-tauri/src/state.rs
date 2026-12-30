pub use crate::platform::{default_device_id, default_device_name};
pub use crate::state_inner::InnerState;
pub use crate::state_types::{
    ui_client_device_id, ui_control_device_id, unix_now, url_encode, ActiveLoginQr, ActivePairQr,
    ActiveSessionView, ClientSessionView, DisplayInfo, PendingApprovalView, PendingOAuth,
    PersistedConfig, SessionStatsView, UiStateSnapshot, DEFAULT_OAUTH_PORT, DEFAULT_SIGNAL_URL,
    DEFAULT_STUN_ADDR, STATE_EVENT,
};

use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Mutex;

#[derive(Clone)]
pub struct AppState {
    pub inner: Arc<Mutex<InnerState>>,
    pub http: reqwest::Client,
}

impl AppState {
    pub fn load_for_app(app: &AppHandle) -> Self {
        let app_data_dir = app.path().app_data_dir().ok();
        let log_path = crate::file_logger::default_log_path(app_data_dir.clone());
        crate::file_logger::init(log_path);

        let config_path = app_data_dir.map(|dir| dir.join("aether-config.json"));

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
