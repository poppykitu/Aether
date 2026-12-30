#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(target_os = "windows")]
mod bridge;
mod ops;
mod payload;
#[cfg(target_os = "windows")]
mod win_sys;

use payload::{pack_installer, SetupManifest};
use std::path::PathBuf;

fn parse_flag_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

fn try_handle_pack_cli(args: &[String]) -> Option<i32> {
    if !args.iter().any(|a| a == "--pack") {
        return None;
    }
    let stub = match parse_flag_value(args, "--stub") {
        Some(v) => PathBuf::from(v),
        None => {
            eprintln!("Missing --stub <path>");
            return Some(2);
        }
    };
    let source = match parse_flag_value(args, "--source") {
        Some(v) => PathBuf::from(v),
        None => {
            eprintln!("Missing --source <dir>");
            return Some(2);
        }
    };
    let out = match parse_flag_value(args, "--out") {
        Some(v) => PathBuf::from(v),
        None => {
            eprintln!("Missing --out <exe>");
            return Some(2);
        }
    };
    let manifest: SetupManifest = match parse_flag_value(args, "--manifest") {
        Some(path) => match std::fs::read(&path).ok().and_then(|b| {
            let sliced = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b);
            serde_json::from_slice(sliced).ok()
        }) {
            Some(m) => m,
            None => {
                eprintln!("Failed to read/parse manifest: {path}");
                return Some(2);
            }
        },
        None => SetupManifest::default(),
    };

    match pack_installer(&stub, &source, &manifest, &out) {
        Ok(summary) => {
            println!(
                "Packed {} ({} bytes: stub={} + payload={} + trailer=48, entries={}, sha256={})",
                summary.output_path.display(),
                summary.total_len,
                summary.stub_len,
                summary.payload_len,
                summary.entry_count,
                summary.sha256_hex
            );
            Some(0)
        }
        Err(e) => {
            eprintln!("Pack failed: {e:#}");
            Some(1)
        }
    }
}

#[cfg(target_os = "windows")]
fn run_gui(args: &[String]) -> anyhow::Result<()> {
    use bridge::{handle_ipc_message, SharedContext, UserEvent};
    use ops::ElevatedPendingAction;
    use std::sync::{Arc, Mutex};
    use tao::dpi::LogicalSize;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::WindowBuilder;
    use wry::WebViewBuilder;

    const INSTALLER_HTML: &str = include_str!("../assets/installer.html");

    let self_exe = std::env::current_exe()?;

    // Require Administrator privileges immediately on GUI launch so the installer/uninstaller
    // can stop elevated Aether processes and manage AetherService without relaunching later.
    if !win_sys::is_elevated() {
        let forward_args: Vec<String> = args.iter().skip(1).cloned().collect();
        win_sys::relaunch_elevated(&self_exe, &forward_args)?;
        return Ok(());
    }

    let (overlay, manifest) = match payload::verify_and_read_manifest(&self_exe) {
        Ok((info, m)) => (Some(info), m),
        Err(_) => (None, SetupManifest::default()),
    };

    let existing = win_sys::detect_existing_install();

    let mut pending_action: Option<ElevatedPendingAction> = None;
    if let Some(state_path) = parse_flag_value(args, "--elevated-state") {
        if let Ok(bytes) = std::fs::read(&state_path) {
            pending_action = serde_json::from_slice(&bytes).ok();
        }
        let _ = std::fs::remove_file(&state_path);
    }

    let forced_uninstall = args.iter().any(|a| a == "--uninstall")
        || self_exe
            .file_name()
            .map(|n| {
                n.to_string_lossy()
                    .to_ascii_lowercase()
                    .contains("uninstall")
            })
            .unwrap_or(false);
    let forced_update = args.iter().any(|a| a == "--update");

    let mode = if let Some(ref pa) = pending_action {
        pa.action.clone()
    } else if forced_uninstall {
        "uninstall".to_string()
    } else if forced_update {
        "update".to_string()
    } else if overlay.is_none() && existing.is_some() {
        "uninstall".to_string()
    } else if existing.is_some() {
        "detected".to_string()
    } else {
        "install".to_string()
    };

    let ctx = Arc::new(SharedContext {
        self_exe,
        mode,
        manifest,
        overlay,
        existing,
        pending_action,
        last_install_dir: Mutex::new(None),
        pending_self_delete: Mutex::new(None),
    });

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let bg_color = if win_sys::is_system_light_theme() {
        (255, 255, 255, 255)
    } else {
        (18, 19, 22, 255)
    };

    let window = WindowBuilder::new()
        .with_title("Aether Setup")
        .with_inner_size(LogicalSize::new(820.0, 540.0))
        .with_resizable(false)
        .with_decorations(false)
        .with_visible(false)
        .build(&event_loop)?;

    // Center window on primary monitor
    if let Some(monitor) = window
        .current_monitor()
        .or_else(|| window.primary_monitor())
    {
        let mon_size = monitor.size();
        let win_size = window.outer_size();
        let x = (mon_size.width as i32 - win_size.width as i32) / 2;
        let y = (mon_size.height as i32 - win_size.height as i32) / 2;
        let mon_pos = monitor.position();
        window.set_outer_position(tao::dpi::PhysicalPosition::new(
            mon_pos.x + x,
            mon_pos.y + y,
        ));
    }

    let ipc_ctx = Arc::clone(&ctx);
    let ipc_proxy = proxy.clone();
    let webview = WebViewBuilder::new()
        .with_background_color(bg_color)
        .with_html(INSTALLER_HTML)
        .with_ipc_handler(move |req| {
            handle_ipc_message(req.body(), Arc::clone(&ipc_ctx), ipc_proxy.clone());
        })
        .build(&window)?;

    // Safety fallback so the window can never stay hidden if the first paint signal is delayed.
    let fallback_proxy = proxy.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1200));
        let _ = fallback_proxy.send_event(UserEvent::ShowWindow);
    });

    let mut shown = false;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::EvalScript(js)) => {
                let _ = webview.evaluate_script(&js);
            }
            Event::UserEvent(UserEvent::ShowWindow) => {
                if !shown {
                    shown = true;
                    window.set_visible(true);
                    window.set_focus();
                }
            }
            Event::UserEvent(UserEvent::DragWindow) => {
                let _ = window.drag_window();
            }
            Event::UserEvent(UserEvent::MinimizeWindow) => {
                window.set_minimized(true);
            }
            Event::UserEvent(UserEvent::CloseWindow) => {
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = try_handle_pack_cli(&args) {
        std::process::exit(code);
    }

    #[cfg(target_os = "windows")]
    if let Err(e) = run_gui(&args) {
        eprintln!("Aether Setup error: {e:#}");
        std::process::exit(1);
    }
}
