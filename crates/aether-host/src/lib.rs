pub mod abr;
pub mod capture;
pub mod ipc;
pub mod keypair_store;
pub mod permissions;
pub mod runtime;
pub mod security;
#[cfg(target_os = "windows")]
pub mod session;
pub mod signaling;
#[cfg(target_os = "windows")]
pub mod win_backend;
#[cfg(target_os = "windows")]
pub mod win_service;

pub use ipc::{channel_sink, stdout_sink, HostEventSink};
pub use runtime::{run_host, HostRuntimeOptions};
pub use signaling::SignalingEndpointConfig;

use aether_proto::{DisplayMode, InputEvent, StreamConfig};
use anyhow::Result;

/// Abstraction over the Windows Virtual Display Driver (IddCx / SudoVDA-style).
pub trait VirtualDisplayDriver: Send + Sync {
    fn attach_display(&self, config: &StreamConfig) -> Result<u32>;
    fn detach_display(&self, display_id: u32) -> Result<()>;
    fn set_physical_monitors_enabled(&self, enabled: bool) -> Result<()>;
}

/// Abstraction over Windows input & controller emulation (ViGEmBus + Phase 2 GIP Xbox Series X|S).
pub trait HostInputSink: Send + Sync {
    fn inject_input(&self, event: InputEvent) -> Result<()>;
}

/// Abstraction over App Launcher on the target display (Apollo-style).
pub trait AppLauncher: Send + Sync {
    fn launch_on_display(&self, app_id: &str, display_mode: DisplayMode) -> Result<()>;
}
