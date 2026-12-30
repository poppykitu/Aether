use crate::state_inner::InnerState;
#[cfg(target_os = "windows")]
use aether_host::{channel_sink, run_host, HostRuntimeOptions, SignalingEndpointConfig};
use aether_proto::{HostCommand, HostConfig, HostEvent};
use std::sync::atomic::Ordering;
use tokio::sync::mpsc;

impl InnerState {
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
        self.host_cmd_tx
            .as_ref()
            .is_some_and(|tx| tx.send(cmd).is_ok())
    }

    pub fn stop_client_process(&mut self) {
        if let Some(stop) = self.client_stop.take() {
            stop.store(true, Ordering::SeqCst);
        }
        if let Some(handle) = self.client_thread.take() {
            let _ = handle.join();
            self.log("Đã ngắt kết nối Client");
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

    pub fn sync_host_config(&mut self) {
        let cfg = self.build_host_config();
        self.send_host_command(HostCommand::UpdateConfig {
            config: Box::new(cfg),
        });
    }

    #[cfg(not(target_os = "windows"))]
    pub fn ensure_host_process(
        &mut self,
        _auth_token: &str,
    ) -> Option<mpsc::UnboundedReceiver<HostEvent>> {
        if self.device_mode == "host" {
            self.log("Chế độ Host chưa được hỗ trợ trên macOS; hãy dùng chế độ Client.");
        }
        None
    }

    #[cfg(target_os = "windows")]
    pub fn ensure_host_process(
        &mut self,
        auth_token: &str,
    ) -> Option<mpsc::UnboundedReceiver<HostEvent>> {
        if self.device_mode == "client" {
            self.stop_host_process();
            return None;
        }
        if crate::platform::is_service_running() {
            let svc_cfg = aether_proto::HostServiceConfig {
                device_id: self.device_id.clone(),
                device_name: self.device_name.clone(),
                signal_url: self.signal_url.clone(),
                stun_url: self.stun_url.clone(),
                auth_token: Some(auth_token.to_string()),
                host_config: self.build_host_config(),
            };
            if self.service_pipe_active
                && self.host_cmd_tx.as_ref().is_some_and(|t| !t.is_closed())
            {
                if self.host_auth_token.as_deref() != Some(auth_token) {
                    self.send_host_command(HostCommand::UpdateServiceConfig {
                        config: Box::new(svc_cfg),
                    });
                    self.host_auth_token = Some(auth_token.to_string());
                }
                return None;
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
        if self.host_thread.as_ref().is_some_and(|h| !h.is_finished()) && self.host_cmd_tx.is_some()
        {
            if self.host_auth_token.as_deref() == Some(auth_token) {
                return None;
            }
            self.stop_host_process();
        }
        let bind_addr = "0.0.0.0:48000".parse().ok()?;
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
        let handle = std::thread::Builder::new()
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
            })
            .ok()?;
        self.log("Đã khởi chạy Aether Host (tích hợp trong cùng tiến trình)");
        self.host_cmd_tx = Some(cmd_tx);
        self.host_thread = Some(handle);
        self.host_auth_token = Some(auth_token.to_string());
        self.host_running = true;
        Some(ev_rx)
    }
}
