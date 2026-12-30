use crate::payload::{extract_payload, write_uninstall_stub, SetupManifest};
use crate::win_sys::{
    add_to_path, create_shortcut, desktop_shortcut_path, dir_size_mb,
    find_running_aether_processes, get_disk_free_mb, is_aether_service_installed,
    is_aether_service_running, program_data_dir, register_aether_protocol,
    register_uninstall_entry, remove_aether_protocol, remove_autostart_and_admin_task,
    remove_from_path, remove_uninstall_entry, run_vmulti_script, start_aether_service,
    start_menu_shortcut_path, stop_aether_service, stop_processes, uninstall_aether_service,
    user_data_dir,
};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallRequest {
    pub scope: String,
    pub path: String,
    pub components: HashMap<String, bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateRequest {
    pub process_strategy: String, // "auto" | "manual"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UninstallRequest {
    pub delete_user_data: bool,
    pub remove_assoc_path: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElevatedPendingAction {
    pub action: String, // "install" | "update" | "uninstall"
    pub install: Option<InstallRequest>,
    pub update: Option<UpdateRequest>,
    pub uninstall: Option<UninstallRequest>,
}

pub fn expand_env_path(raw: &str) -> PathBuf {
    let mut out = raw.to_string();
    for var in [
        "LocalAppData",
        "APPDATA",
        "ProgramFiles",
        "ProgramData",
        "USERPROFILE",
    ] {
        if let Ok(val) = std::env::var(var) {
            let needle = format!("%{var}%");
            if let Some(pos) = out.to_ascii_lowercase().find(&needle.to_ascii_lowercase()) {
                out.replace_range(pos..pos + needle.len(), &val);
            }
        }
    }
    PathBuf::from(out)
}

pub fn run_install<F>(
    req: &InstallRequest,
    self_exe: &Path,
    manifest: &SetupManifest,
    mut emit: F,
) -> Result<PathBuf>
where
    F: FnMut(u8, &str, &str),
{
    let is_machine = req.scope == "machine";
    let dest_dir = expand_env_path(&req.path);
    if dest_dir.as_os_str().is_empty() {
        bail!("Destination path cannot be empty.");
    }

    emit(
        5,
        "Checking disk space...",
        "Verifying target directory and free disk space.",
    );
    if let Some(free_mb) = get_disk_free_mb(&dest_dir) {
        if free_mb < manifest.base_size_mb + 20 {
            bail!(
                "Insufficient disk space ({free_mb} MB available, need at least {} MB).",
                manifest.base_size_mb + 20
            );
        }
    }
    fs::create_dir_all(&dest_dir)
        .with_context(|| format!("Cannot create installation folder {}", dest_dir.display()))?;

    let install_cli = *req.components.get("cli").unwrap_or(&false);
    let install_assoc = *req.components.get("assoc").unwrap_or(&true);
    let install_shortcut = *req.components.get("shortcut").unwrap_or(&true);
    let install_vmulti = *req.components.get("vmulti").unwrap_or(&false);

    emit(
        15,
        "Verifying package signature...",
        "Checking payload SHA-256 digest.",
    );
    let cli_files: Vec<&str> = manifest
        .components
        .iter()
        .find(|c| c.id == "cli")
        .map(|c| c.files.iter().map(String::as_str).collect())
        .unwrap_or_default();

    extract_payload(
        self_exe,
        &dest_dir,
        |entry| {
            if manifest.core_files.iter().any(|c| c == entry) {
                return true;
            }
            if install_cli && cli_files.contains(&entry) {
                return true;
            }
            false
        },
        |idx, total, name| {
            let ratio = idx as f32 / total.max(1) as f32;
            let pct = (18.0 + ratio * 52.0) as u8;
            emit(
                pct,
                &format!("Extracting {name}..."),
                &format!("Extracted {name}"),
            );
        },
    )?;

    emit(72, "Writing uninstaller...", "Creating Uninstall.exe stub.");
    let uninstall_exe = dest_dir.join("Uninstall.exe");
    write_uninstall_stub(self_exe, &uninstall_exe)?;

    let main_exe = dest_dir.join("aether-windows.exe");
    emit(80, "Creating shortcuts...", "Adding Start Menu shortcut.");
    let start_lnk = start_menu_shortcut_path(is_machine);
    let _ = create_shortcut(&main_exe, &start_lnk, &dest_dir, &manifest.product_name);
    if install_shortcut {
        let desk_lnk = desktop_shortcut_path(is_machine);
        let _ = create_shortcut(&main_exe, &desk_lnk, &dest_dir, &manifest.product_name);
        emit(84, "Creating shortcuts...", "Added Desktop shortcut.");
    }

    if install_assoc {
        emit(
            87,
            "Registering protocol handler...",
            "Registering aether:// URI scheme.",
        );
        let _ = register_aether_protocol(&main_exe, is_machine);
    }

    if install_cli && !cli_files.is_empty() {
        emit(
            90,
            "Updating PATH...",
            "Adding installation directory to PATH.",
        );
        let _ = add_to_path(&dest_dir, is_machine);
    }

    if install_vmulti {
        let vmulti_script = dest_dir.join("resources").join("manage-vmulti.ps1");
        emit(
            93,
            "Installing VMulti virtual HID driver...",
            "Running manage-vmulti.ps1 -Action Install.",
        );
        if let Err(e) = run_vmulti_script(&vmulti_script, "Install") {
            emit(
                94,
                "VMulti driver skipped",
                &format!("Warning: VMulti driver installation failed ({e}). You can retry later in Settings."),
            );
        }
    }

    emit(
        97,
        "Registering application...",
        "Writing Windows Uninstall registry entry.",
    );
    let size_kb = (dir_size_mb(&dest_dir) * 1024).min(u32::MAX as u64) as u32;
    register_uninstall_entry(
        &req.scope,
        &manifest.product_name,
        &manifest.version,
        &manifest.publisher,
        &dest_dir,
        size_kb.max(1024),
    )?;

    emit(100, "Installation complete.", "Aether is ready to launch.");
    Ok(dest_dir)
}

pub fn run_update<F>(
    req: &UpdateRequest,
    scope: &str,
    install_dir: &Path,
    self_exe: &Path,
    manifest: &SetupManifest,
    mut emit: F,
) -> Result<()>
where
    F: FnMut(u8, &str, &str),
{
    let was_service_running = is_aether_service_running();
    let procs = find_running_aether_processes();
    if !procs.is_empty() {
        if req.process_strategy == "auto" {
            emit(
                10,
                "Stopping running instances...",
                &format!("Closing {} running Aether process(es).", procs.len()),
            );
            let pids: Vec<u32> = procs.iter().map(|p| p.pid).collect();
            stop_processes(&pids);
        } else {
            bail!("Aether is still running. Close it and try again.");
        }
    }

    if was_service_running {
        emit(
            16,
            "Stopping AetherService...",
            "Pausing background host service for update.",
        );
        let _ = stop_aether_service();
    }

    emit(
        22,
        "Creating backup...",
        "Backing up existing binaries for safe rollback.",
    );
    let clean_dir = expand_env_path(
        install_dir
            .to_string_lossy()
            .trim_matches(|c: char| c.is_whitespace() || c == '\0' || c == '"'),
    );
    let install_dir = clean_dir.as_path();
    let backup_dir = install_dir.join(".aether-backup");
    let _ = fs::remove_dir_all(&backup_dir);
    fs::create_dir_all(&backup_dir)
        .with_context(|| format!("Failed to create backup dir {}", backup_dir.display()))?;

    let mut backed_up: Vec<(PathBuf, PathBuf)> = Vec::new();
    for rel in &manifest.core_files {
        let src = install_dir.join(rel);
        if src.exists() {
            let dst = backup_dir.join(rel);
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent)?;
            }
            if fs::rename(&src, &dst).is_ok() {
                backed_up.push((dst, src));
            }
        }
    }

    let had_cli = install_dir.join("aether-host.exe").exists()
        || install_dir.join("aether-client.exe").exists();
    let cli_files: Vec<&str> = manifest
        .components
        .iter()
        .find(|c| c.id == "cli")
        .map(|c| c.files.iter().map(String::as_str).collect())
        .unwrap_or_default();

    let extract_res = extract_payload(
        self_exe,
        install_dir,
        |entry| {
            manifest.core_files.iter().any(|c| c == entry)
                || (had_cli && cli_files.contains(&entry))
        },
        |idx, total, name| {
            let ratio = idx as f32 / total.max(1) as f32;
            let pct = (26.0 + ratio * 56.0) as u8;
            emit(
                pct,
                &format!("Updating {name}..."),
                &format!("Replaced {name}"),
            );
        },
    );

    if let Err(err) = extract_res {
        emit(
            0,
            "Rolling back...",
            &format!("Update failed ({err}). Restoring previous version."),
        );
        for (bak, orig) in backed_up {
            let _ = fs::rename(&bak, &orig);
        }
        let _ = fs::remove_dir_all(&backup_dir);
        if was_service_running {
            let _ = start_aether_service();
        }
        return Err(err);
    }

    emit(
        86,
        "Updating uninstaller...",
        "Refreshing Uninstall.exe stub.",
    );
    let uninstall_exe = install_dir.join("Uninstall.exe");
    let _ = write_uninstall_stub(self_exe, &uninstall_exe);

    let size_kb = (dir_size_mb(install_dir) * 1024).min(u32::MAX as u64) as u32;
    register_uninstall_entry(
        scope,
        &manifest.product_name,
        &manifest.version,
        &manifest.publisher,
        install_dir,
        size_kb.max(1024),
    )?;

    emit(
        94,
        "Cleaning backup files...",
        "Removing temporary rollback directory.",
    );
    let _ = fs::remove_dir_all(&backup_dir);

    if was_service_running {
        emit(
            97,
            "Restarting AetherService...",
            "Restoring background host service.",
        );
        let _ = start_aether_service();
    }

    emit(
        100,
        "Update complete.",
        &format!("Updated to v{}.", manifest.version),
    );
    Ok(())
}

pub fn run_uninstall<F>(
    req: &UninstallRequest,
    scope: &str,
    install_dir: &Path,
    self_exe: &Path,
    mut emit: F,
) -> Result<()>
where
    F: FnMut(u8, &str, &str),
{
    let is_machine = scope == "machine";

    emit(
        10,
        "Stopping running instances...",
        "Checking for active Aether processes.",
    );
    let procs = find_running_aether_processes();
    if !procs.is_empty() {
        let pids: Vec<u32> = procs.iter().map(|p| p.pid).collect();
        stop_processes(&pids);
    }

    if is_aether_service_installed() {
        emit(
            22,
            "Removing AetherService...",
            "Stopping and unregistering Windows service.",
        );
        let _ = uninstall_aether_service();
    }

    if req.remove_assoc_path {
        emit(
            38,
            "Removing system integrations...",
            "Cleaning autostart, Task Scheduler, PATH, and aether://.",
        );
        remove_autostart_and_admin_task();
        remove_aether_protocol(is_machine);
        remove_from_path(install_dir, is_machine);

        let vmulti_script = install_dir.join("resources").join("manage-vmulti.ps1");
        if vmulti_script.exists() {
            emit(
                48,
                "Checking VMulti driver...",
                "Attempting VMulti cleanup if installed.",
            );
            let _ = run_vmulti_script(&vmulti_script, "Uninstall");
        }
    }

    emit(
        62,
        "Removing shortcuts...",
        "Deleting Start Menu and Desktop shortcuts.",
    );
    let _ = fs::remove_file(start_menu_shortcut_path(is_machine));
    let _ = fs::remove_file(desktop_shortcut_path(is_machine));

    emit(
        74,
        "Removing application files...",
        &format!("Deleting files in {}", install_dir.display()),
    );
    if install_dir.exists() {
        remove_dir_except_self(install_dir, self_exe);
    }

    if req.delete_user_data {
        emit(
            88,
            "Deleting user data...",
            "Removing %AppData%\\app.aether.stream and %ProgramData%\\Aether.",
        );
        let _ = fs::remove_dir_all(user_data_dir());
        let _ = fs::remove_dir_all(program_data_dir());
    }

    emit(
        95,
        "Cleaning Registry...",
        "Removing Windows Uninstall registration.",
    );
    remove_uninstall_entry(scope);
    remove_uninstall_entry(if is_machine { "user" } else { "machine" });

    emit(100, "Uninstall complete.", "Aether has been removed.");
    Ok(())
}

fn remove_dir_except_self(dir: &Path, self_exe: &Path) {
    let self_canon = fs::canonicalize(self_exe).ok();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                remove_dir_except_self(&path, self_exe);
                let _ = fs::remove_dir(&path);
            } else {
                let is_self = self_canon
                    .as_ref()
                    .and_then(|sc| fs::canonicalize(&path).ok().map(|pc| pc == *sc))
                    .unwrap_or(false);
                if !is_self {
                    let _ = fs::remove_file(&path);
                }
            }
        }
    }
}
