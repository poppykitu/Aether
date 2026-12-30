use crate::ops::{
    run_install, run_uninstall, run_update, ElevatedPendingAction, InstallRequest,
    UninstallRequest, UpdateRequest,
};
use crate::payload::{OverlayInfo, SetupManifest};
use crate::win_sys::{
    default_install_dir, dir_size_mb, find_running_aether_processes, get_disk_free_mb,
    is_aether_service_running, is_elevated, launch_exe, open_folder_in_explorer, pick_folder,
    program_data_dir, relaunch_elevated, schedule_self_delete, user_data_dir, ExistingInstall,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tao::event_loop::EventLoopProxy;

#[derive(Debug, Clone)]
pub enum UserEvent {
    EvalScript(String),
    ShowWindow,
    DragWindow,
    MinimizeWindow,
    CloseWindow,
}

#[derive(Debug, Clone, Serialize)]
pub struct InitPayload {
    pub mode: String,
    pub product_name: String,
    pub publisher: String,
    pub architecture: String,
    pub version: String,
    pub build_date: String,
    pub payload_sha256: String,
    pub base_size_mb: u64,
    pub user_data_size_mb: u64,
    pub user_data_path: String,
    pub default_user_path: String,
    pub default_machine_path: String,
    pub installed_version: Option<String>,
    pub installed_path: Option<String>,
    pub installed_scope: Option<String>,
    pub is_elevated: bool,
    pub disk_free_mb: Option<u64>,
    pub has_payload: bool,
    pub components: Vec<crate::payload::ComponentManifest>,
    pub release_notes: Vec<String>,
    pub running_processes: Vec<crate::win_sys::RunningProcess>,
    pub service_running: bool,
    pub pending_action: Option<ElevatedPendingAction>,
}

#[derive(Debug, Deserialize)]
pub struct IncomingMsg {
    #[serde(rename = "type")]
    pub msg_type: String,
    #[serde(default)]
    pub payload: Value,
}

pub struct SharedContext {
    pub self_exe: PathBuf,
    pub mode: String,
    pub manifest: SetupManifest,
    pub overlay: Option<OverlayInfo>,
    pub existing: Option<ExistingInstall>,
    pub pending_action: Option<ElevatedPendingAction>,
    pub last_install_dir: Mutex<Option<PathBuf>>,
    pub pending_self_delete: Mutex<Option<(PathBuf, PathBuf)>>,
}

pub fn build_eval_js(event_type: &str, payload: &Value) -> String {
    let msg = serde_json::json!({
        "type": event_type,
        "payload": payload,
    });
    let json = serde_json::to_string(&msg).unwrap_or_else(|_| "{}".to_string());
    format!(
        "if (window.__aetherOnHostMessage) {{ window.__aetherOnHostMessage({json}); }} else {{ window.postMessage({json}, '*'); }}"
    )
}

pub fn emit_ui(proxy: &EventLoopProxy<UserEvent>, event_type: &str, payload: Value) {
    let _ = proxy.send_event(UserEvent::EvalScript(build_eval_js(event_type, &payload)));
}

pub fn build_init_payload(ctx: &SharedContext) -> InitPayload {
    let user_data = user_data_dir();
    let total_data_mb = dir_size_mb(&user_data) + dir_size_mb(&program_data_dir());
    let default_user = default_install_dir("user");
    let default_machine = default_install_dir("machine");
    let disk_free = get_disk_free_mb(&default_user);
    let sha = ctx
        .overlay
        .as_ref()
        .map(OverlayInfo::sha256_hex)
        .unwrap_or_else(|| "stub-uninstaller".to_string());

    InitPayload {
        mode: ctx.mode.clone(),
        product_name: ctx.manifest.product_name.clone(),
        publisher: ctx.manifest.publisher.clone(),
        architecture: ctx.manifest.architecture.clone(),
        version: ctx.manifest.version.clone(),
        build_date: ctx.manifest.build_date.clone(),
        payload_sha256: sha,
        base_size_mb: ctx.manifest.base_size_mb,
        user_data_size_mb: total_data_mb,
        user_data_path: user_data.to_string_lossy().to_string(),
        default_user_path: default_user.to_string_lossy().to_string(),
        default_machine_path: default_machine.to_string_lossy().to_string(),
        installed_version: ctx.existing.as_ref().map(|e| e.version.clone()),
        installed_path: ctx.existing.as_ref().map(|e| e.install_path.clone()),
        installed_scope: ctx.existing.as_ref().map(|e| e.scope.clone()),
        is_elevated: is_elevated(),
        disk_free_mb: disk_free,
        has_payload: ctx.overlay.is_some(),
        components: ctx.manifest.components.clone(),
        release_notes: ctx.manifest.release_notes.clone(),
        running_processes: find_running_aether_processes(),
        service_running: is_aether_service_running(),
        pending_action: ctx.pending_action.clone(),
    }
}

fn spawn_elevated_with_state(
    self_exe: &std::path::Path,
    pending: &ElevatedPendingAction,
) -> anyhow::Result<()> {
    let state_file =
        std::env::temp_dir().join(format!("aether_setup_elevated_{}.json", std::process::id()));
    let json = serde_json::to_vec(pending)?;
    std::fs::write(&state_file, json)?;
    let args = vec![
        "--elevated-state".to_string(),
        state_file.to_string_lossy().to_string(),
    ];
    relaunch_elevated(self_exe, &args)
}

pub fn handle_ipc_message(raw: &str, ctx: Arc<SharedContext>, proxy: EventLoopProxy<UserEvent>) {
    let Ok(msg) = serde_json::from_str::<IncomingMsg>(raw) else {
        return;
    };

    match msg.msg_type.as_str() {
        "app:ready" => {
            let init = build_init_payload(&ctx);
            if let Ok(val) = serde_json::to_value(init) {
                emit_ui(&proxy, "app:init", val);
            }
        }
        "window:show" => {
            let _ = proxy.send_event(UserEvent::ShowWindow);
        }
        "window:drag" => {
            let _ = proxy.send_event(UserEvent::DragWindow);
        }
        "window:minimize" => {
            let _ = proxy.send_event(UserEvent::MinimizeWindow);
        }
        "window:close" => {
            let _ = proxy.send_event(UserEvent::CloseWindow);
        }
        "dialog:browse" => {
            let proxy_bg = proxy.clone();
            std::thread::spawn(move || {
                if let Some(folder) = pick_folder("Select installation folder for Aether") {
                    emit_ui(
                        &proxy_bg,
                        "dialog:browseResult",
                        serde_json::json!({ "path": folder.to_string_lossy().to_string() }),
                    );
                }
            });
        }
        "shell:openPath" => {
            let _ = open_folder_in_explorer(&user_data_dir());
        }
        "process:check" | "process:closeRunning" => {
            let action = msg
                .payload
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("recheck")
                .to_string();
            let proxy_bg = proxy.clone();
            std::thread::spawn(move || {
                if action == "autoCloseAndRestart" {
                    let procs = find_running_aether_processes();
                    let pids: Vec<u32> = procs.iter().map(|p| p.pid).collect();
                    crate::win_sys::stop_processes(&pids);
                }
                let running = find_running_aether_processes();
                let svc = is_aether_service_running();
                emit_ui(
                    &proxy_bg,
                    "process:status",
                    serde_json::json!({
                        "running": !running.is_empty() || svc,
                        "processes": running,
                        "serviceRunning": svc
                    }),
                );
            });
        }
        "install:start" => {
            let Ok(req) = serde_json::from_value::<InstallRequest>(msg.payload) else {
                emit_ui(
                    &proxy,
                    "execution:error",
                    serde_json::json!({ "message": "Invalid installation configuration." }),
                );
                return;
            };
            let needs_admin =
                req.scope == "machine" || *req.components.get("vmulti").unwrap_or(&false);
            if needs_admin && !is_elevated() {
                let pending = ElevatedPendingAction {
                    action: "install".to_string(),
                    install: Some(req),
                    update: None,
                    uninstall: None,
                };
                match spawn_elevated_with_state(&ctx.self_exe, &pending) {
                    Ok(()) => {
                        let _ = proxy.send_event(UserEvent::CloseWindow);
                    }
                    Err(e) => emit_ui(
                        &proxy,
                        "execution:error",
                        serde_json::json!({ "message": e.to_string() }),
                    ),
                }
                return;
            }
            let ctx_bg = Arc::clone(&ctx);
            let proxy_bg = proxy.clone();
            std::thread::spawn(move || {
                let res = run_install(
                    &req,
                    &ctx_bg.self_exe,
                    &ctx_bg.manifest,
                    |progress, task, log| {
                        emit_ui(
                            &proxy_bg,
                            "execution:progress",
                            serde_json::json!({ "progress": progress, "task": task, "log": log }),
                        );
                    },
                );
                match res {
                    Ok(dir) => {
                        if let Ok(mut g) = ctx_bg.last_install_dir.lock() {
                            *g = Some(dir.clone());
                        }
                        emit_ui(
                            &proxy_bg,
                            "execution:complete",
                            serde_json::json!({ "path": dir.to_string_lossy().to_string() }),
                        );
                    }
                    Err(e) => emit_ui(
                        &proxy_bg,
                        "execution:error",
                        serde_json::json!({ "message": format!("{e:#}") }),
                    ),
                }
            });
        }
        "update:start" => {
            let req =
                serde_json::from_value::<UpdateRequest>(msg.payload).unwrap_or(UpdateRequest {
                    process_strategy: "auto".to_string(),
                });
            let Some(existing) = ctx.existing.clone() else {
                emit_ui(
                    &proxy,
                    "execution:error",
                    serde_json::json!({ "message": "No existing installation found." }),
                );
                return;
            };
            if existing.scope == "machine" && !is_elevated() {
                let pending = ElevatedPendingAction {
                    action: "update".to_string(),
                    install: None,
                    update: Some(req),
                    uninstall: None,
                };
                match spawn_elevated_with_state(&ctx.self_exe, &pending) {
                    Ok(()) => {
                        let _ = proxy.send_event(UserEvent::CloseWindow);
                    }
                    Err(e) => emit_ui(
                        &proxy,
                        "execution:error",
                        serde_json::json!({ "message": e.to_string() }),
                    ),
                }
                return;
            }
            let ctx_bg = Arc::clone(&ctx);
            let proxy_bg = proxy.clone();
            std::thread::spawn(move || {
                let install_dir = PathBuf::from(&existing.install_path);
                let res = run_update(
                    &req,
                    &existing.scope,
                    &install_dir,
                    &ctx_bg.self_exe,
                    &ctx_bg.manifest,
                    |progress, task, log| {
                        emit_ui(
                            &proxy_bg,
                            "execution:progress",
                            serde_json::json!({ "progress": progress, "task": task, "log": log }),
                        );
                    },
                );
                match res {
                    Ok(()) => {
                        if let Ok(mut g) = ctx_bg.last_install_dir.lock() {
                            *g = Some(install_dir.clone());
                        }
                        emit_ui(
                            &proxy_bg,
                            "execution:complete",
                            serde_json::json!({ "path": install_dir.to_string_lossy().to_string() }),
                        );
                    }
                    Err(e) => emit_ui(
                        &proxy_bg,
                        "execution:error",
                        serde_json::json!({ "message": format!("{e:#}") }),
                    ),
                }
            });
        }
        "uninstall:start" => {
            let req = serde_json::from_value::<UninstallRequest>(msg.payload).unwrap_or(
                UninstallRequest {
                    delete_user_data: false,
                    remove_assoc_path: true,
                },
            );
            let scope = ctx
                .existing
                .as_ref()
                .map(|e| e.scope.clone())
                .unwrap_or_else(|| "user".to_string());
            let install_dir = ctx
                .existing
                .as_ref()
                .map(|e| PathBuf::from(&e.install_path))
                .or_else(|| ctx.self_exe.parent().map(PathBuf::from))
                .unwrap_or_else(|| default_install_dir("user"));
            if scope == "machine" && !is_elevated() {
                let pending = ElevatedPendingAction {
                    action: "uninstall".to_string(),
                    install: None,
                    update: None,
                    uninstall: Some(req),
                };
                match spawn_elevated_with_state(&ctx.self_exe, &pending) {
                    Ok(()) => {
                        let _ = proxy.send_event(UserEvent::CloseWindow);
                    }
                    Err(e) => emit_ui(
                        &proxy,
                        "execution:error",
                        serde_json::json!({ "message": e.to_string() }),
                    ),
                }
                return;
            }
            let ctx_bg = Arc::clone(&ctx);
            let proxy_bg = proxy.clone();
            std::thread::spawn(move || {
                let res = run_uninstall(
                    &req,
                    &scope,
                    &install_dir,
                    &ctx_bg.self_exe,
                    |progress, task, log| {
                        emit_ui(
                            &proxy_bg,
                            "execution:progress",
                            serde_json::json!({ "progress": progress, "task": task, "log": log }),
                        );
                    },
                );
                match res {
                    Ok(()) => {
                        if let Ok(mut g) = ctx_bg.pending_self_delete.lock() {
                            *g = Some((ctx_bg.self_exe.clone(), install_dir.clone()));
                        }
                        emit_ui(&proxy_bg, "execution:complete", serde_json::json!({}));
                    }
                    Err(e) => emit_ui(
                        &proxy_bg,
                        "execution:error",
                        serde_json::json!({ "message": format!("{e:#}") }),
                    ),
                }
            });
        }
        "installer:finish" => {
            let launch = msg
                .payload
                .get("launch")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if launch {
                if let Some(dir) = ctx.last_install_dir.lock().ok().and_then(|g| g.clone()) {
                    let _ = launch_exe(&dir.join("aether-windows.exe"));
                }
            }
            let _ = proxy.send_event(UserEvent::CloseWindow);
        }
        "updater:finish" => {
            let relaunch = msg
                .payload
                .get("relaunch")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if relaunch {
                if let Some(dir) = ctx
                    .last_install_dir
                    .lock()
                    .ok()
                    .and_then(|g| g.clone())
                    .or_else(|| {
                        ctx.existing
                            .as_ref()
                            .map(|e| PathBuf::from(&e.install_path))
                    })
                {
                    let _ = launch_exe(&dir.join("aether-windows.exe"));
                }
            }
            let _ = proxy.send_event(UserEvent::CloseWindow);
        }
        "uninstaller:finish" => {
            if let Some((self_exe, install_dir)) = ctx
                .pending_self_delete
                .lock()
                .ok()
                .and_then(|mut g| g.take())
            {
                let in_install_dir = self_exe
                    .parent()
                    .map(|p| p == install_dir.as_path())
                    .unwrap_or(false);
                if in_install_dir {
                    schedule_self_delete(&self_exe, &install_dir);
                }
            }
            let _ = proxy.send_event(UserEvent::CloseWindow);
        }
        _ => {}
    }
}
