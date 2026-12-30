use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SERVICE_DOES_NOT_EXIST, HANDLE, MAX_PATH};
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Services::{
    ControlService, DeleteService, OpenSCManagerW, OpenServiceW, QueryServiceStatusEx,
    StartServiceW, SC_MANAGER_ALL_ACCESS, SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO,
    SERVICE_ALL_ACCESS, SERVICE_CONTROL_STOP, SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START,
    SERVICE_STATUS, SERVICE_STATUS_PROCESS, SERVICE_STOP, SERVICE_STOPPED,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, TerminateProcess, PROCESS_TERMINATE,
};
use windows_sys::Win32::UI::Shell::{
    SHBrowseForFolderW, SHGetPathFromIDListW, ShellExecuteExW, BIF_NEWDIALOGSTYLE,
    BIF_RETURNONLYFSDIRS, BROWSEINFOW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE};
use winreg::RegKey;

pub const UNINSTALL_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Aether";
pub const SERVICE_NAME: &str = "AetherService";
pub const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_VALUE_NAME: &str = "Aether";
pub const ADMIN_TASK_NAME: &str = "AetherHostAdmin";
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const WATCHED_PROCESS_NAMES: &[&str] =
    &["aether-windows.exe", "aether-host.exe", "aether-client.exe"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExistingInstall {
    pub scope: String, // "user" | "machine"
    pub version: String,
    pub install_path: String,
    pub uninstall_string: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunningProcess {
    pub pid: u32,
    pub name: String,
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn from_wide_nul(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    std::ffi::OsString::from_wide(&buf[..end])
        .to_string_lossy()
        .to_string()
}

pub fn default_install_dir(scope: &str) -> PathBuf {
    if scope == "machine" {
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_string());
        PathBuf::from(pf).join("Aether")
    } else {
        let local = std::env::var("LocalAppData")
            .unwrap_or_else(|_| r"C:\Users\Default\AppData\Local".to_string());
        PathBuf::from(local).join("Programs").join("Aether")
    }
}

pub fn user_data_dir() -> PathBuf {
    let appdata = std::env::var("APPDATA")
        .unwrap_or_else(|_| r"C:\Users\Default\AppData\Roaming".to_string());
    PathBuf::from(appdata).join("app.aether.stream")
}

pub fn program_data_dir() -> PathBuf {
    let pd = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".to_string());
    PathBuf::from(pd).join("Aether")
}

pub fn dir_size_mb(path: &Path) -> u64 {
    fn walk(p: &Path, total: &mut u64) {
        if let Ok(entries) = std::fs::read_dir(p) {
            for entry in entries.flatten() {
                let ep = entry.path();
                if let Ok(meta) = entry.metadata() {
                    if meta.is_dir() {
                        walk(&ep, total);
                    } else {
                        *total = total.saturating_add(meta.len());
                    }
                }
            }
        }
    }
    let mut bytes = 0u64;
    if path.exists() {
        walk(path, &mut bytes);
    }
    if bytes == 0 {
        0
    } else {
        (bytes / (1024 * 1024)).max(1)
    }
}

pub fn detect_existing_install() -> Option<ExistingInstall> {
    let checks = [(HKEY_CURRENT_USER, "user"), (HKEY_LOCAL_MACHINE, "machine")];
    for (hive, scope) in checks {
        let root = RegKey::predef(hive);
        if let Ok(key) = root.open_subkey_with_flags(UNINSTALL_KEY_PATH, KEY_READ) {
            let version: String = key.get_value("DisplayVersion").unwrap_or_default();
            let raw_path: String = key.get_value("InstallLocation").unwrap_or_default();
            let install_path = raw_path
                .trim_matches(|c: char| c.is_whitespace() || c == '\0' || c == '"')
                .to_string();
            let uninstall_string: Option<String> = key.get_value("UninstallString").ok();
            if !install_path.is_empty() {
                return Some(ExistingInstall {
                    scope: scope.to_string(),
                    version: if version.is_empty() {
                        "0.1.0".to_string()
                    } else {
                        version.trim_matches('\0').trim().to_string()
                    },
                    install_path,
                    uninstall_string,
                });
            }
        }
    }
    None
}

pub fn is_system_light_theme() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) = hkcu.open_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        KEY_READ,
    ) {
        if let Ok(val) = key.get_value::<u32, _>("AppsUseLightTheme") {
            return val != 0;
        }
    }
    true
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

pub fn relaunch_elevated(exe: &Path, args: &[String]) -> Result<()> {
    let verb_w = to_wide("runas");
    let file_w = to_wide(&exe.to_string_lossy());
    let params = args
        .iter()
        .map(|a| {
            if a.contains(' ') {
                format!("\"{}\"", a.replace('"', "\\\""))
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let params_w = to_wide(&params);

    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = verb_w.as_ptr();
    info.lpFile = file_w.as_ptr();
    info.lpParameters = params_w.as_ptr();
    info.nShow = SW_SHOWNORMAL;

    let ok = unsafe { ShellExecuteExW(&mut info) };
    if ok == 0 {
        bail!("UAC elevation was cancelled or denied.");
    }
    if !info.hProcess.is_null() {
        unsafe { CloseHandle(info.hProcess) };
    }
    Ok(())
}

pub fn get_disk_free_mb(path: &Path) -> Option<u64> {
    let mut probe = path.to_path_buf();
    while !probe.exists() {
        if !probe.pop() {
            break;
        }
    }
    let root_str = if probe.as_os_str().is_empty() {
        "C:\\".to_string()
    } else {
        probe.to_string_lossy().to_string()
    };
    let wide = to_wide(&root_str);
    let mut free_avail = 0u64;
    let mut total_bytes = 0u64;
    let mut total_free = 0u64;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_avail,
            &mut total_bytes,
            &mut total_free,
        )
    };
    if ok != 0 {
        Some(free_avail / (1024 * 1024))
    } else {
        None
    }
}

pub fn pick_folder(title: &str) -> Option<PathBuf> {
    let title_w = to_wide(title);
    let mut bi: BROWSEINFOW = unsafe { std::mem::zeroed() };
    bi.lpszTitle = title_w.as_ptr();
    bi.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
    let pidl = unsafe { SHBrowseForFolderW(&bi) };
    if pidl.is_null() {
        return None;
    }
    let mut path_buf = vec![0u16; MAX_PATH as usize];
    let ok = unsafe { SHGetPathFromIDListW(pidl, path_buf.as_mut_ptr()) };
    unsafe { CoTaskMemFree(pidl.cast()) };
    if ok == 0 {
        return None;
    }
    let s = from_wide_nul(&path_buf);
    if s.is_empty() {
        None
    } else {
        Some(PathBuf::from(s))
    }
}

pub fn find_running_aether_processes() -> Vec<RunningProcess> {
    let my_pid = std::process::id();
    let mut found = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == (-1isize as HANDLE) || snap.is_null() {
            return found;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let exe = from_wide_nul(&entry.szExeFile);
                let lower = exe.to_ascii_lowercase();
                if entry.th32ProcessID != my_pid
                    && WATCHED_PROCESS_NAMES.iter().any(|&w| w == lower)
                {
                    found.push(RunningProcess {
                        pid: entry.th32ProcessID,
                        name: exe,
                    });
                }
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    found
}

pub fn stop_processes(pids: &[u32]) {
    if pids.is_empty() {
        return;
    }
    let my_pid = std::process::id();
    for &pid in pids {
        if pid == 0 || pid == my_pid {
            continue;
        }
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if !h.is_null() {
                TerminateProcess(h, 0);
                CloseHandle(h);
            }
        }
    }
    std::thread::sleep(Duration::from_millis(350));
}

pub fn is_aether_service_installed() -> bool {
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return false;
        }
        let name_w = to_wide(SERVICE_NAME);
        let svc = OpenServiceW(scm, name_w.as_ptr(), SERVICE_QUERY_STATUS);
        let exists = !svc.is_null();
        if exists {
            CloseHandle(svc);
        }
        CloseHandle(scm);
        exists
    }
}

pub fn is_aether_service_running() -> bool {
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return false;
        }
        let name_w = to_wide(SERVICE_NAME);
        let svc = OpenServiceW(scm, name_w.as_ptr(), SERVICE_QUERY_STATUS);
        if svc.is_null() {
            CloseHandle(scm);
            return false;
        }
        let mut ssp: SERVICE_STATUS_PROCESS = std::mem::zeroed();
        let mut needed = 0u32;
        let ok = QueryServiceStatusEx(
            svc,
            SC_STATUS_PROCESS_INFO,
            (&mut ssp as *mut SERVICE_STATUS_PROCESS).cast(),
            std::mem::size_of::<SERVICE_STATUS_PROCESS>() as u32,
            &mut needed,
        );
        CloseHandle(svc);
        CloseHandle(scm);
        ok != 0 && ssp.dwCurrentState == SERVICE_RUNNING
    }
}

pub fn stop_aether_service() -> Result<()> {
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return Ok(());
        }
        let name_w = to_wide(SERVICE_NAME);
        let svc = OpenServiceW(scm, name_w.as_ptr(), SERVICE_STOP | SERVICE_QUERY_STATUS);
        if svc.is_null() {
            CloseHandle(scm);
            return Ok(());
        }
        let mut status: SERVICE_STATUS = std::mem::zeroed();
        let _ = ControlService(svc, SERVICE_CONTROL_STOP, &mut status);
        for _ in 0..25 {
            let mut ssp: SERVICE_STATUS_PROCESS = std::mem::zeroed();
            let mut needed = 0u32;
            if QueryServiceStatusEx(
                svc,
                SC_STATUS_PROCESS_INFO,
                (&mut ssp as *mut SERVICE_STATUS_PROCESS).cast(),
                std::mem::size_of::<SERVICE_STATUS_PROCESS>() as u32,
                &mut needed,
            ) != 0
                && ssp.dwCurrentState == SERVICE_STOPPED
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        CloseHandle(svc);
        CloseHandle(scm);
    }
    Ok(())
}

pub fn start_aether_service() -> Result<()> {
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return Ok(());
        }
        let name_w = to_wide(SERVICE_NAME);
        let svc = OpenServiceW(scm, name_w.as_ptr(), SERVICE_START | SERVICE_QUERY_STATUS);
        if svc.is_null() {
            CloseHandle(scm);
            return Ok(());
        }
        let _ = StartServiceW(svc, 0, null());
        CloseHandle(svc);
        CloseHandle(scm);
    }
    Ok(())
}

pub fn uninstall_aether_service() -> Result<()> {
    let _ = stop_aether_service();
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_ALL_ACCESS);
        if scm.is_null() {
            return Ok(());
        }
        let name_w = to_wide(SERVICE_NAME);
        let svc = OpenServiceW(scm, name_w.as_ptr(), SERVICE_ALL_ACCESS);
        if svc.is_null() {
            let err = windows_sys::Win32::Foundation::GetLastError();
            CloseHandle(scm);
            if err == ERROR_SERVICE_DOES_NOT_EXIST {
                return Ok(());
            }
            return Ok(());
        }
        let _ = DeleteService(svc);
        CloseHandle(svc);
        CloseHandle(scm);
    }
    Ok(())
}

pub fn register_uninstall_entry(
    scope: &str,
    product_name: &str,
    version: &str,
    publisher: &str,
    install_dir: &Path,
    estimated_size_kb: u32,
) -> Result<()> {
    let hive = if scope == "machine" {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    };
    let root = RegKey::predef(hive);
    let (key, _) = root
        .create_subkey(UNINSTALL_KEY_PATH)
        .with_context(|| format!("Failed to write Uninstall registry key for scope={scope}"))?;

    let exe_path = install_dir.join("aether-windows.exe");
    let uninstall_exe = install_dir.join("Uninstall.exe");

    key.set_value("DisplayName", &product_name)?;
    key.set_value("DisplayVersion", &version)?;
    key.set_value("Publisher", &publisher)?;
    key.set_value(
        "InstallLocation",
        &install_dir.to_string_lossy().to_string(),
    )?;
    key.set_value("DisplayIcon", &format!("{},0", exe_path.to_string_lossy()))?;
    key.set_value(
        "UninstallString",
        &format!("\"{}\" --uninstall", uninstall_exe.to_string_lossy()),
    )?;
    key.set_value(
        "QuietUninstallString",
        &format!("\"{}\" --uninstall", uninstall_exe.to_string_lossy()),
    )?;
    key.set_value("NoModify", &1u32)?;
    key.set_value("NoRepair", &1u32)?;
    key.set_value("EstimatedSize", &estimated_size_kb)?;
    Ok(())
}

pub fn remove_uninstall_entry(scope: &str) {
    let hive = if scope == "machine" {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    };
    let _ = RegKey::predef(hive).delete_subkey_all(UNINSTALL_KEY_PATH);
}

fn env_key(is_machine: bool) -> (winreg::HKEY, &'static str) {
    if is_machine {
        (
            HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        )
    } else {
        (HKEY_CURRENT_USER, "Environment")
    }
}

pub fn add_to_path(dir: &Path, is_machine: bool) -> Result<()> {
    let dir_str = dir.to_string_lossy().to_string();
    let (hive, subkey) = env_key(is_machine);
    let root = RegKey::predef(hive);
    let key = root.open_subkey_with_flags(subkey, KEY_READ | KEY_WRITE)?;
    let current: String = key.get_value("Path").unwrap_or_default();
    let already_present = current
        .split(';')
        .any(|p| p.trim().eq_ignore_ascii_case(dir_str.trim()));
    if !already_present {
        let next = if current.trim().is_empty() {
            dir_str
        } else if current.ends_with(';') {
            format!("{current}{dir_str}")
        } else {
            format!("{current};{dir_str}")
        };
        key.set_value("Path", &next)?;
    }
    Ok(())
}

pub fn remove_from_path(dir: &Path, is_machine: bool) {
    let dir_str = dir.to_string_lossy().to_string();
    let (hive, subkey) = env_key(is_machine);
    let root = RegKey::predef(hive);
    if let Ok(key) = root.open_subkey_with_flags(subkey, KEY_READ | KEY_WRITE) {
        let current: String = key.get_value("Path").unwrap_or_default();
        let filtered: Vec<&str> = current
            .split(';')
            .filter(|p| {
                let t = p.trim();
                !t.is_empty() && !t.eq_ignore_ascii_case(dir_str.trim())
            })
            .collect();
        let _ = key.set_value("Path", &filtered.join(";"));
    }
}

pub fn register_aether_protocol(exe_path: &Path, is_machine: bool) -> Result<()> {
    let (hive, base) = if is_machine {
        (HKEY_LOCAL_MACHINE, r"Software\Classes\aether")
    } else {
        (HKEY_CURRENT_USER, r"Software\Classes\aether")
    };
    let root = RegKey::predef(hive);
    let (key, _) = root.create_subkey(base)?;
    key.set_value("", &"URL:Aether Protocol")?;
    key.set_value("URL Protocol", &"")?;

    let (icon_key, _) = key.create_subkey("DefaultIcon")?;
    icon_key.set_value("", &format!("\"{}\",0", exe_path.to_string_lossy()))?;

    let (cmd_key, _) = key.create_subkey(r"shell\open\command")?;
    cmd_key.set_value("", &format!("\"{}\" \"%1\"", exe_path.to_string_lossy()))?;
    Ok(())
}

pub fn remove_aether_protocol(is_machine: bool) {
    let hive = if is_machine {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    };
    let _ = RegKey::predef(hive).delete_subkey_all(r"Software\Classes\aether");
}

pub fn remove_autostart_and_admin_task() {
    let root = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) = root.open_subkey_with_flags(RUN_KEY_PATH, KEY_WRITE) {
        let _ = key.delete_value(RUN_VALUE_NAME);
    }
    let _ = Command::new("schtasks.exe")
        .args(["/Delete", "/TN", ADMIN_TASK_NAME, "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
}

pub fn start_menu_shortcut_path(is_machine: bool) -> PathBuf {
    let base = if is_machine {
        std::env::var("ProgramData")
            .map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs"))
            .unwrap_or_else(|_| {
                PathBuf::from(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs")
            })
    } else {
        std::env::var("APPDATA")
            .map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs"))
            .unwrap_or_else(|_| {
                PathBuf::from(
                    r"C:\Users\Default\AppData\Roaming\Microsoft\Windows\Start Menu\Programs",
                )
            })
    };
    base.join("Aether.lnk")
}

pub fn desktop_shortcut_path(is_machine: bool) -> PathBuf {
    let base = if is_machine {
        std::env::var("PUBLIC")
            .map(|p| PathBuf::from(p).join("Desktop"))
            .unwrap_or_else(|_| PathBuf::from(r"C:\Users\Public\Desktop"))
    } else {
        std::env::var("USERPROFILE")
            .map(|p| PathBuf::from(p).join("Desktop"))
            .unwrap_or_else(|_| PathBuf::from(r"C:\Users\Default\Desktop"))
    };
    base.join("Aether.lnk")
}

pub fn create_shortcut(
    target: &Path,
    lnk_path: &Path,
    working_dir: &Path,
    desc: &str,
) -> Result<()> {
    if let Some(parent) = lnk_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let esc = |s: &str| s.replace('\'', "''");
    let script = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $s = $ws.CreateShortcut('{}'); \
         $s.TargetPath = '{}'; \
         $s.WorkingDirectory = '{}'; \
         $s.IconLocation = '{},0'; \
         $s.Description = '{}'; \
         $s.Save()",
        esc(&lnk_path.to_string_lossy()),
        esc(&target.to_string_lossy()),
        esc(&working_dir.to_string_lossy()),
        esc(&target.to_string_lossy()),
        esc(desc),
    );
    let status = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .context("Failed to execute PowerShell to create shortcut")?;
    if !status.success() {
        bail!("PowerShell shortcut creation exited with status {status}");
    }
    Ok(())
}

pub fn run_vmulti_script(script_path: &Path, action: &str) -> Result<()> {
    if !script_path.exists() {
        return Ok(());
    }
    let status = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
            &script_path.to_string_lossy(),
            "-Action",
            action,
            "-Silent",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .with_context(|| format!("Failed to run VMulti script ({action})"))?;
    if !status.success() {
        bail!("VMulti driver script ({action}) exited with status {status}");
    }
    Ok(())
}

pub fn open_folder_in_explorer(path: &Path) -> Result<()> {
    let _ = std::fs::create_dir_all(path);
    Command::new("explorer.exe")
        .arg(path)
        .spawn()
        .context("Failed to open Explorer")?;
    Ok(())
}

pub fn launch_exe(path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let mut cmd = Command::new(path);
    if let Some(parent) = path.parent() {
        cmd.current_dir(parent);
    }
    cmd.spawn()
        .with_context(|| format!("Failed to launch {}", path.display()))?;
    Ok(())
}

/// Schedules deletion of `uninstall_exe` and its parent directory after the process exits.
pub fn schedule_self_delete(uninstall_exe: &Path, install_dir: &Path) {
    let cmd_str = format!(
        "ping -n 3 127.0.0.1 >nul & del /f /q \"{}\" & rmdir \"{}\"",
        uninstall_exe.to_string_lossy(),
        install_dir.to_string_lossy()
    );
    let _ = Command::new("cmd.exe")
        .args(["/C", &cmd_str])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_dirs_are_non_empty() {
        assert!(!default_install_dir("user").as_os_str().is_empty());
        assert!(!default_install_dir("machine").as_os_str().is_empty());
        assert!(user_data_dir()
            .to_string_lossy()
            .contains("app.aether.stream"));
        assert!(program_data_dir().to_string_lossy().contains("Aether"));
    }
}
