use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

pub fn default_device_name() -> String {
    #[cfg(target_os = "windows")]
    {
        std::env::var("COMPUTERNAME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Aether-Windows-Host".to_string())
    }
    #[cfg(target_os = "macos")]
    {
        let scutil = std::process::Command::new("scutil")
            .args(["--get", "ComputerName"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        scutil
            .or_else(|| {
                std::env::var("HOSTNAME")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_else(|| "Aether-macOS".to_string())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        std::env::var("HOSTNAME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Aether-Desktop".to_string())
    }
}

pub fn default_device_id(name: &str) -> String {
    let prefix = if cfg!(target_os = "macos") {
        "mac"
    } else if cfg!(target_os = "windows") {
        "win"
    } else {
        "desk"
    };
    let slug: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        format!("aether-{prefix}")
    } else {
        format!("{prefix}-{}", &trimmed[..trimmed.len().min(24)])
    }
}

pub fn default_device_mode() -> String {
    #[cfg(target_os = "windows")]
    {
        "both".to_string()
    }
    #[cfg(not(target_os = "windows"))]
    {
        "client".to_string()
    }
}

pub fn init_log_message() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "Aether macOS (Tauri v2) khởi tạo sẵn sàng (chế độ Client native Metal/VideoToolbox)"
    }
    #[cfg(not(target_os = "macos"))]
    {
        "Aether Windows (Tauri v2) khởi tạo sẵn sàng"
    }
}

pub fn is_service_installed() -> bool {
    #[cfg(target_os = "windows")]
    {
        aether_host::win_service::is_service_installed()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

pub fn is_service_running() -> bool {
    #[cfg(target_os = "windows")]
    {
        aether_host::win_service::is_service_running()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

pub fn install_and_start_service() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        aether_host::win_service::install_and_start_service()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Dịch vụ hệ thống (AetherService SYSTEM) chỉ khả dụng trên Windows.".into())
    }
}

pub fn restart_service() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        aether_host::win_service::restart_service()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Dịch vụ hệ thống (AetherService SYSTEM) chỉ khả dụng trên Windows.".into())
    }
}

pub fn uninstall_service() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        aether_host::win_service::uninstall_service()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Dịch vụ hệ thống (AetherService SYSTEM) chỉ khả dụng trên Windows.".into())
    }
}

/// Resolves the `aether-client` binary path on macOS (bundled next to app executable or in Cargo target).
pub fn resolve_client_binary() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("aether-client");
            if sibling.is_file() {
                return sibling;
            }
        }
    }
    for rel in ["target/release/aether-client", "target/debug/aether-client"] {
        let p = PathBuf::from(rel);
        if p.is_file() {
            return p;
        }
    }
    PathBuf::from("aether-client")
}

/// Parameters for launching the standalone `aether-client` process on macOS so AppKit owns the main thread.
pub struct MacClientLaunch {
    pub signal_url: String,
    pub stun_url: String,
    pub auth_token: String,
    pub device_id: String,
    pub device_name: String,
    pub target_device_id: String,
    pub invite_code: Option<String>,
    pub max_fps: u32,
    pub codec_pref: String,
    pub resolution: String,
    pub use_vdd: bool,
    pub max_bitrate_kbps: Option<u32>,
    pub render_scale: String,
    pub show_hud: bool,
    pub audio_muted: bool,
    pub output_index: u32,
    pub window_title: String,
}

fn strip_ansi_codes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            let _ = chars.next();
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn spawn_pipe_reader<R: std::io::Read + Send + 'static>(
    reader: R,
    prefix: &'static str,
    on_log: Arc<dyn Fn(String) + Send + Sync>,
) {
    use std::io::{BufRead, BufReader};
    let _ = std::thread::Builder::new()
        .name("aether-client-log".into())
        .spawn(move || {
            for line in BufReader::new(reader).lines().map_while(Result::ok) {
                let clean = strip_ansi_codes(line.trim());
                if !clean.is_empty() {
                    on_log(format!("{prefix}{clean}"));
                }
            }
        });
}

/// Spawns `aether-client` and returns `(stop_flag, watcher_thread)`.
pub fn spawn_client_process(
    launch: MacClientLaunch,
    on_log: Arc<dyn Fn(String) + Send + Sync>,
    on_exit: impl FnOnce(Option<String>) + Send + 'static,
) -> Result<(Arc<AtomicBool>, std::thread::JoinHandle<()>), String> {
    use std::process::Stdio;
    let bin = resolve_client_binary();
    on_log(format!(
        "[client] Khởi chạy {} -> target={} ({} | {}fps | {} | vdd={})",
        bin.display(),
        launch.target_device_id,
        launch.codec_pref,
        launch.max_fps,
        launch.resolution,
        launch.use_vdd
    ));
    let mut cmd = std::process::Command::new(&bin);
    cmd.arg(&launch.signal_url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("AETHER_SIGNAL_URL", &launch.signal_url)
        .env("AETHER_STUN_ADDR", &launch.stun_url)
        .env("AETHER_GOOGLE_TOKEN", &launch.auth_token)
        .env("AETHER_DEVICE_ID", &launch.device_id)
        .env("AETHER_DEVICE_NAME", &launch.device_name)
        .env("AETHER_TARGET_DEVICE", &launch.target_device_id)
        .env("AETHER_MAX_FPS", launch.max_fps.to_string())
        .env("AETHER_CODEC", &launch.codec_pref)
        .env("AETHER_RESOLUTION", &launch.resolution)
        .env("AETHER_USE_VDD", if launch.use_vdd { "1" } else { "0" })
        .env(
            "AETHER_MAX_BITRATE_KBPS",
            launch.max_bitrate_kbps.unwrap_or(0).to_string(),
        )
        .env("AETHER_RENDER_SCALE", &launch.render_scale)
        .env("AETHER_SHOW_HUD", if launch.show_hud { "1" } else { "0" })
        .env(
            "AETHER_AUDIO_MUTED",
            if launch.audio_muted { "1" } else { "0" },
        )
        .env("AETHER_OUTPUT_INDEX", launch.output_index.to_string())
        .env("AETHER_WINDOW_TITLE", &launch.window_title)
        .env("RUST_LOG", "info");
    if let Some(code) = launch.invite_code.filter(|s| !s.trim().is_empty()) {
        cmd.env("AETHER_INVITE_CODE", code);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Không thể khởi chạy {} ({e})", bin.display()))?;
    if let Some(stdout) = child.stdout.take() {
        spawn_pipe_reader(stdout, "[client] ", Arc::clone(&on_log));
    }
    if let Some(stderr) = child.stderr.take() {
        spawn_pipe_reader(stderr, "[client] ", Arc::clone(&on_log));
    }
    let stop_flag = Arc::new(AtomicBool::new(false));
    let watch_stop = Arc::clone(&stop_flag);

    let handle = std::thread::Builder::new()
        .name("aether-client-watcher".into())
        .spawn(move || {
            let err_msg = loop {
                if watch_stop.load(Ordering::Relaxed) {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                match child.try_wait() {
                    Ok(Some(status)) if status.success() => break None,
                    Ok(Some(status)) => {
                        break Some(format!("aether-client thoát với mã {status}"));
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(120)),
                    Err(e) => break Some(format!("Lỗi theo dõi tiến trình client: {e}")),
                }
            };
            on_exit(err_msg);
        })
        .map_err(|e| format!("Không thể theo dõi aether-client: {e}"))?;

    Ok((stop_flag, handle))
}
