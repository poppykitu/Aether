/// Holds the process-wide Windows single-instance mutex so only one `aether-windows.exe` runs.
#[cfg(target_os = "windows")]
pub struct SingleInstanceGuard {
    _handle: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(not(target_os = "windows"))]
pub struct SingleInstanceGuard;

/// Acquires the single-instance lock.
/// If another instance is already running, restores/focuses its window and returns `None`.
#[cfg(target_os = "windows")]
pub fn acquire_or_focus_existing() -> Option<SingleInstanceGuard> {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
    };

    let is_relaunch = std::env::args().any(|a| a == "--relaunch");
    let attempts = if is_relaunch { 30 } else { 1 };
    let mutex_name: Vec<u16> = "Local\\AetherWindowsSingleton\0".encode_utf16().collect();

    for i in 0..attempts {
        let handle = unsafe { CreateMutexW(std::ptr::null(), 1, mutex_name.as_ptr()) };
        if handle.is_null() {
            return Some(SingleInstanceGuard { _handle: handle });
        }
        if unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
            return Some(SingleInstanceGuard { _handle: handle });
        }
        unsafe { CloseHandle(handle) };
        if i + 1 < attempts {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }

    let title: Vec<u16> = "Aether\0".encode_utf16().collect();
    let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
    if !hwnd.is_null() {
        unsafe {
            ShowWindow(hwnd, SW_SHOW);
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
    }
    None
}

#[cfg(not(target_os = "windows"))]
pub fn acquire_or_focus_existing() -> Option<SingleInstanceGuard> {
    Some(SingleInstanceGuard)
}
