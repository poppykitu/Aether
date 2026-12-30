const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE_NAME: &str = "Aether";
#[cfg(target_os = "windows")]
const ADMIN_TASK_NAME: &str = "AetherHostAdmin";
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Formats the Windows Registry Run command value for an executable path.
pub fn format_run_command(exe_path: &std::path::Path) -> String {
    format!("\"{}\"", exe_path.display())
}

#[cfg(target_os = "windows")]
fn run_schtasks_elevated_uac(params: &str) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_CANCELLED, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, WaitForSingleObject, INFINITE,
    };
    use windows_sys::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    let verb = to_wide("runas");
    let file = to_wide("schtasks.exe");
    let args = to_wide(params);

    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = SEE_MASK_NOCLOSEPROCESS;
    sei.lpVerb = verb.as_ptr();
    sei.lpFile = file.as_ptr();
    sei.lpParameters = args.as_ptr();
    sei.nShow = SW_HIDE;

    let ok = unsafe { ShellExecuteExW(&mut sei) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        if err == ERROR_CANCELLED {
            return Err("Bạn đã hủy hộp thoại cấp quyền Administrator (UAC).".into());
        }
        return Err(format!("Không thể mở hộp thoại UAC (err={err})."));
    }

    if !sei.hProcess.is_null() {
        let wait = unsafe { WaitForSingleObject(sei.hProcess, INFINITE) };
        let mut exit_code: u32 = 1;
        if wait == WAIT_OBJECT_0 {
            unsafe { GetExitCodeProcess(sei.hProcess, &mut exit_code) };
        }
        unsafe { CloseHandle(sei.hProcess) };
        if exit_code != 0 {
            return Err(format!("schtasks.exe thất bại với mã lỗi {exit_code}."));
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn run_schtasks(args: &[&str], uac_params: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Không thể chạy schtasks.exe: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        if detail.to_ascii_lowercase().contains("access is denied") {
            run_schtasks_elevated_uac(uac_params)
        } else {
            Err(format!("Không thể cấu hình Task Scheduler: {detail}"))
        }
    }
}

#[cfg(target_os = "windows")]
fn delete_admin_task() -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("schtasks.exe")
        .args(["/Delete", "/TN", ADMIN_TASK_NAME, "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    if let Ok(o) = out {
        if o.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&o.stderr)
            .trim()
            .to_ascii_lowercase();
        let stdout = String::from_utf8_lossy(&o.stdout)
            .trim()
            .to_ascii_lowercase();
        if stderr.contains("access is denied") || stdout.contains("access is denied") {
            return run_schtasks_elevated_uac(&format!("/Delete /TN {ADMIN_TASK_NAME} /F"));
        }
    }
    Ok(())
}

/// Enables or disables launching Aether automatically when Windows starts,
/// either as standard user (HKCU Run) or elevated Administrator (Task Scheduler `/RL HIGHEST`).
#[cfg(target_os = "windows")]
pub fn set_auto_start_with_mode(enabled: bool, as_admin: bool) -> Result<(), String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey(RUN_KEY_PATH)
        .map_err(|e| format!("Không thể mở Registry Run key: {e}"))?;

    if !enabled {
        match key.delete_value(RUN_VALUE_NAME) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Không thể tắt khởi động cùng Windows: {e}")),
        }
        delete_admin_task()?;
        return Ok(());
    }

    let exe = std::env::current_exe()
        .map_err(|e| format!("Không thể xác định đường dẫn ứng dụng: {e}"))?;
    let value = format_run_command(&exe);

    if as_admin {
        let escaped_tr = value.replace('"', "\\\"");
        let uac_params = format!(
            "/Create /TN {ADMIN_TASK_NAME} /TR \"{escaped_tr}\" /SC ONLOGON /RL HIGHEST /F"
        );
        run_schtasks(
            &[
                "/Create",
                "/TN",
                ADMIN_TASK_NAME,
                "/TR",
                &value,
                "/SC",
                "ONLOGON",
                "/RL",
                "HIGHEST",
                "/F",
            ],
            &uac_params,
        )?;
        let _ = key.delete_value(RUN_VALUE_NAME);
    } else {
        delete_admin_task()?;
        key.set_value(RUN_VALUE_NAME, &value)
            .map_err(|e| format!("Không thể bật khởi động cùng Windows: {e}"))?;
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn set_auto_start_with_mode(_enabled: bool, _as_admin: bool) -> Result<(), String> {
    Ok(())
}

/// Enables or disables standard user auto-start (HKCU Run key).
pub fn set_auto_start(enabled: bool) -> Result<(), String> {
    set_auto_start_with_mode(enabled, false)
}

/// Returns `true` if the current Windows process is running with elevated Administrator privileges.
#[cfg(target_os = "windows")]
pub fn is_process_elevated() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut token: HANDLE = std::ptr::null_mut();
    let ok = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) };
    if ok == 0 || token.is_null() {
        return false;
    }
    let mut elev = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut ret_len: u32 = 0;
    let info_ok = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            &mut elev as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
    };
    unsafe { CloseHandle(token) };
    info_ok != 0 && elev.TokenIsElevated != 0
}

#[cfg(not(target_os = "windows"))]
pub fn is_process_elevated() -> bool {
    false
}

/// Launches a new elevated instance of Aether via UAC (`ShellExecuteExW` `"runas"`).
#[cfg(target_os = "windows")]
pub fn relaunch_as_admin() -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_CANCELLED};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SHELLEXECUTEINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let exe = std::env::current_exe()
        .map_err(|e| format!("Không thể xác định đường dẫn ứng dụng: {e}"))?;
    let to_wide = |s: &OsStr| -> Vec<u16> { s.encode_wide().chain(Some(0)).collect() };
    let verb = to_wide(OsStr::new("runas"));
    let file = to_wide(exe.as_os_str());
    let params = to_wide(OsStr::new("--relaunch"));

    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.lpVerb = verb.as_ptr();
    sei.lpFile = file.as_ptr();
    sei.lpParameters = params.as_ptr();
    sei.nShow = SW_SHOWNORMAL;

    let ok = unsafe { ShellExecuteExW(&mut sei) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        if err == ERROR_CANCELLED {
            return Err("Bạn đã hủy hộp thoại cấp quyền Administrator (UAC).".into());
        }
        return Err(format!("Không thể mở lại với quyền Admin (err={err})."));
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn relaunch_as_admin() -> Result<(), String> {
    Ok(())
}

/// Checks whether the elevated Task Scheduler entry (`AetherHostAdmin`) currently exists.
#[cfg(target_os = "windows")]
pub fn is_auto_start_admin_enabled() -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("schtasks.exe")
        .args(["/Query", "/TN", ADMIN_TASK_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .is_ok_and(|o| o.status.success())
}

#[cfg(not(target_os = "windows"))]
pub fn is_auto_start_admin_enabled() -> bool {
    false
}

/// Checks whether Aether auto-start (either standard Run key or Admin Task) is enabled.
#[cfg(target_os = "windows")]
pub fn is_auto_start_enabled() -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let run_enabled = hkcu
        .open_subkey(RUN_KEY_PATH)
        .ok()
        .and_then(|key| key.get_value::<String, _>(RUN_VALUE_NAME).ok())
        .is_some_and(|v| !v.trim().is_empty());
    run_enabled || is_auto_start_admin_enabled()
}

#[cfg(not(target_os = "windows"))]
pub fn is_auto_start_enabled() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn format_run_command_quotes_spaces() {
        let cmd = format_run_command(Path::new(r"C:\Program Files\Aether\aether-windows.exe"));
        assert_eq!(cmd, r#""C:\Program Files\Aether\aether-windows.exe""#);
    }
}
