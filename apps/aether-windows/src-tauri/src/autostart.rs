#[cfg(target_os = "macos")]
pub use crate::autostart_mac::{is_auto_start_enabled, set_auto_start};

#[cfg(target_os = "windows")]
pub use crate::autostart_win::{
    format_run_command, is_auto_start_admin_enabled, is_auto_start_enabled, is_process_elevated,
    relaunch_as_admin, set_auto_start, set_auto_start_with_mode,
};

#[cfg(target_os = "macos")]
pub fn set_auto_start_with_mode(enabled: bool, _as_admin: bool) -> Result<(), String> {
    crate::autostart_mac::set_auto_start(enabled)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn set_auto_start_with_mode(_enabled: bool, _as_admin: bool) -> Result<(), String> {
    Ok(())
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn set_auto_start(enabled: bool) -> Result<(), String> {
    set_auto_start_with_mode(enabled, false)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn is_auto_start_enabled() -> bool {
    false
}

#[cfg(not(target_os = "windows"))]
pub fn is_process_elevated() -> bool {
    false
}

#[cfg(not(target_os = "windows"))]
pub fn relaunch_as_admin() -> Result<(), String> {
    Err("Chức năng nâng quyền Admin (UAC) chỉ khả dụng trên Windows.".into())
}

#[cfg(not(target_os = "windows"))]
pub fn is_auto_start_admin_enabled() -> bool {
    false
}
