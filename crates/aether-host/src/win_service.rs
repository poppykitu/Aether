use crate::ipc::channel_sink;
use crate::runtime::{run_host, HostRuntimeOptions};
use crate::signaling::SignalingEndpointConfig;
use aether_proto::{HostCommand, HostConfig, HostEvent, HostServiceConfig, HOST_PIPE_NAME};
use std::ffi::OsStr;
use std::net::SocketAddr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::ServerOptions;
use tokio::sync::{broadcast, mpsc};
use tracing::{error, info, warn};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, ERROR_ACCESS_DENIED, ERROR_CANCELLED,
    ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_DOES_NOT_EXIST, HANDLE, HLOCAL, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
use windows_sys::Win32::Security::{
    DuplicateTokenEx, SecurityImpersonation, SetTokenInformation, TokenPrimary, TokenSessionId,
    PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_ALL_ACCESS,
};
use windows_sys::Win32::System::RemoteDesktop::WTSGetActiveConsoleSessionId;
use windows_sys::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, ControlService, CreateServiceW, DeleteService,
    OpenSCManagerW, OpenServiceW, QueryServiceStatusEx, RegisterServiceCtrlHandlerExW,
    SetServiceStatus, StartServiceCtrlDispatcherW, StartServiceW, SC_ACTION, SC_ACTION_RESTART,
    SC_HANDLE, SC_MANAGER_ALL_ACCESS, SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO,
    SERVICE_ALL_ACCESS, SERVICE_AUTO_START, SERVICE_CONFIG_FAILURE_ACTIONS,
    SERVICE_CONTROL_INTERROGATE, SERVICE_CONTROL_SESSIONCHANGE, SERVICE_CONTROL_SHUTDOWN,
    SERVICE_CONTROL_STOP, SERVICE_ERROR_NORMAL, SERVICE_FAILURE_ACTIONSW, SERVICE_QUERY_STATUS,
    SERVICE_RUNNING, SERVICE_START_PENDING, SERVICE_STATUS, SERVICE_STATUS_HANDLE,
    SERVICE_STATUS_PROCESS, SERVICE_STOPPED, SERVICE_STOP_PENDING, SERVICE_TABLE_ENTRYW,
    SERVICE_WIN32_OWN_PROCESS,
};
use windows_sys::Win32::System::Threading::{
    CreateProcessAsUserW, GetCurrentProcess, GetExitCodeProcess, OpenProcessToken,
    TerminateProcess, WaitForSingleObject, CREATE_NO_WINDOW, INFINITE, PROCESS_INFORMATION,
    STARTUPINFOW,
};
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

pub const SERVICE_NAME: &str = "AetherService";
pub const SERVICE_DISPLAY_NAME: &str = "Aether Streaming Service";

const DEFAULT_SIGNAL_URL: &str = "https://bwfoyyxgiqpsdjkfniml.supabase.co";
const DEFAULT_STUN_ADDR: &str = "stun.l.google.com:19302";
const CHILD_STOP_EVENT_NAME: &str = "Global\\AetherServiceChildStop";
const EVENT_SYNCHRONIZE: u32 = 0x0010_0000;

extern "system" {
    fn CreateEventW(
        lpEventAttributes: *const SECURITY_ATTRIBUTES,
        bManualReset: i32,
        bInitialState: i32,
        lpName: *const u16,
    ) -> HANDLE;
    fn OpenEventW(dwDesiredAccess: u32, bInheritHandle: i32, lpName: *const u16) -> HANDLE;
    fn SetEvent(hEvent: HANDLE) -> i32;
    fn ResetEvent(hEvent: HANDLE) -> i32;
}

fn create_child_stop_event() -> HANDLE {
    let sddl = to_wide("D:(A;;GA;;;SY)(A;;GA;;;BA)");
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1, // SDDL_REVISION_1
            &mut sd,
            null_mut(),
        )
    };
    if ok == 0 {
        return null_mut();
    }
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd,
        bInheritHandle: 0,
    };
    let name_w = to_wide(CHILD_STOP_EVENT_NAME);
    let ev = unsafe { CreateEventW(&sa, 1, 0, name_w.as_ptr()) };
    unsafe {
        LocalFree(sd as HLOCAL);
    }
    ev
}

fn stop_child_gracefully(proc_handle: HANDLE, stop_event: HANDLE) {
    unsafe {
        if !stop_event.is_null() {
            SetEvent(stop_event);
        }
        let wait = WaitForSingleObject(proc_handle, 2500);
        if wait != WAIT_OBJECT_0 {
            TerminateProcess(proc_handle, 0);
        }
        CloseHandle(proc_handle);
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

/// Checks if `--service`, `--service-child`, `--install-service`, or `--uninstall-service` was passed.
pub fn maybe_handle_cli_args() -> Option<i32> {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--service") {
        return Some(match run_windows_service() {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("AetherService error: {e:#}");
                1
            }
        });
    }
    if args.iter().any(|a| a == "--service-child") {
        return Some(match run_service_child() {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("AetherService child error: {e:#}");
                1
            }
        });
    }
    if args.iter().any(|a| a == "--install-service") {
        return Some(match install_and_start_service() {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("Install service failed: {e}");
                1
            }
        });
    }
    if args.iter().any(|a| a == "--uninstall-service") {
        return Some(match uninstall_service() {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("Uninstall service failed: {e}");
                1
            }
        });
    }
    if args.iter().any(|a| a == "--restart-service") {
        return Some(match restart_service() {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("Restart service failed: {e}");
                1
            }
        });
    }
    if args.iter().any(|a| a == "--stop-service") {
        return Some(match stop_service() {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("Stop service failed: {e}");
                1
            }
        });
    }
    None
}

/// Returns `true` if `AetherService` is registered in Windows Service Control Manager.
pub fn is_service_installed() -> bool {
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return false;
        }
        let name = to_wide(SERVICE_NAME);
        let svc = OpenServiceW(scm, name.as_ptr(), SERVICE_QUERY_STATUS);
        let exists = !svc.is_null();
        if !svc.is_null() {
            CloseHandle(svc as HANDLE);
        }
        CloseHandle(scm as HANDLE);
        exists
    }
}

/// Returns `true` if `AetherService` is currently in `SERVICE_RUNNING` state.
pub fn is_service_running() -> bool {
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return false;
        }
        let name = to_wide(SERVICE_NAME);
        let svc = OpenServiceW(scm, name.as_ptr(), SERVICE_QUERY_STATUS);
        if svc.is_null() {
            CloseHandle(scm as HANDLE);
            return false;
        }
        let mut ssp: SERVICE_STATUS_PROCESS = std::mem::zeroed();
        let mut needed: u32 = 0;
        let ok = QueryServiceStatusEx(
            svc,
            SC_STATUS_PROCESS_INFO,
            &mut ssp as *mut _ as *mut u8,
            std::mem::size_of::<SERVICE_STATUS_PROCESS>() as u32,
            &mut needed,
        );
        CloseHandle(svc as HANDLE);
        CloseHandle(scm as HANDLE);
        ok != 0 && ssp.dwCurrentState == SERVICE_RUNNING
    }
}

fn configure_service_recovery(svc: SC_HANDLE) {
    let mut actions = [
        SC_ACTION {
            Type: SC_ACTION_RESTART,
            Delay: 2000,
        },
        SC_ACTION {
            Type: SC_ACTION_RESTART,
            Delay: 5000,
        },
        SC_ACTION {
            Type: SC_ACTION_RESTART,
            Delay: 10000,
        },
    ];
    let mut failure = SERVICE_FAILURE_ACTIONSW {
        dwResetPeriod: 86400,
        lpRebootMsg: null_mut(),
        lpCommand: null_mut(),
        cActions: actions.len() as u32,
        lpsaActions: actions.as_mut_ptr(),
    };
    unsafe {
        ChangeServiceConfig2W(
            svc,
            SERVICE_CONFIG_FAILURE_ACTIONS,
            &mut failure as *mut _ as *mut _,
        );
    }
}

/// Installs (or updates) `AetherService` as `LocalSystem` auto-start and starts it immediately.
pub fn install_and_start_service() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let bin_path = format!("\"{}\" --service", exe.display());
    let bin_w = to_wide(&bin_path);
    let name_w = to_wide(SERVICE_NAME);
    let disp_w = to_wide(SERVICE_DISPLAY_NAME);

    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_ALL_ACCESS);
        if scm.is_null() {
            let err = GetLastError();
            if err == ERROR_ACCESS_DENIED {
                return run_self_elevated_uac("--install-service");
            }
            return Err(format!("OpenSCManagerW failed (err={err})"));
        }

        let mut svc = OpenServiceW(scm, name_w.as_ptr(), SERVICE_ALL_ACCESS);
        if svc.is_null() {
            svc = CreateServiceW(
                scm,
                name_w.as_ptr(),
                disp_w.as_ptr(),
                SERVICE_ALL_ACCESS,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_AUTO_START,
                SERVICE_ERROR_NORMAL,
                bin_w.as_ptr(),
                null(),
                null_mut(),
                null(),
                null(), // LocalSystem
                null(),
            );
            if svc.is_null() {
                let err = GetLastError();
                CloseHandle(scm as HANDLE);
                return Err(format!("CreateServiceW failed (err={err})"));
            }
        } else {
            ChangeServiceConfigW(
                svc,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_AUTO_START,
                SERVICE_ERROR_NORMAL,
                bin_w.as_ptr(),
                null(),
                null_mut(),
                null(),
                null(),
                null(),
                disp_w.as_ptr(),
            );
        }

        configure_service_recovery(svc);

        if StartServiceW(svc, 0, null()) == 0 {
            let err = GetLastError();
            if err != ERROR_SERVICE_ALREADY_RUNNING {
                CloseHandle(svc as HANDLE);
                CloseHandle(scm as HANDLE);
                if err == 1072 {
                    return Err(
                        "Service cũ đang được Windows xóa dở (err=1072). Hãy đóng cửa sổ Services/Task Manager nếu đang mở, đợi vài giây hoặc khởi động lại máy rồi bấm lại."
                            .into(),
                    );
                }
                return Err(format!("StartServiceW failed (err={err})"));
            }
        }

        CloseHandle(svc as HANDLE);
        CloseHandle(scm as HANDLE);
    }
    crate::win_backend::detach_virtual_display();
    Ok(())
}

/// Stops and removes `AetherService` from Windows Service Control Manager.
pub fn uninstall_service() -> Result<(), String> {
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_ALL_ACCESS);
        if scm.is_null() {
            let err = GetLastError();
            if err == ERROR_ACCESS_DENIED {
                return run_self_elevated_uac("--uninstall-service");
            }
            return Err(format!("OpenSCManagerW failed (err={err})"));
        }
        let name_w = to_wide(SERVICE_NAME);
        let svc = OpenServiceW(scm, name_w.as_ptr(), SERVICE_ALL_ACCESS);
        if svc.is_null() {
            let err = GetLastError();
            CloseHandle(scm as HANDLE);
            if err == ERROR_SERVICE_DOES_NOT_EXIST {
                return Ok(());
            }
            return Err(format!("OpenServiceW failed (err={err})"));
        }
        let mut status: SERVICE_STATUS = std::mem::zeroed();
        ControlService(svc, SERVICE_CONTROL_STOP, &mut status);
        for _ in 0..20 {
            let mut ssp: SERVICE_STATUS_PROCESS = std::mem::zeroed();
            let mut needed = 0;
            if QueryServiceStatusEx(
                svc,
                SC_STATUS_PROCESS_INFO,
                &mut ssp as *mut _ as *mut u8,
                std::mem::size_of::<SERVICE_STATUS_PROCESS>() as u32,
                &mut needed,
            ) != 0
                && ssp.dwCurrentState == SERVICE_STOPPED
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let ok = DeleteService(svc);
        let err = GetLastError();
        CloseHandle(svc as HANDLE);
        CloseHandle(scm as HANDLE);
        // 1072 = ERROR_SERVICE_MARKED_FOR_DELETE (already stopped & scheduled for removal by SCM)
        if ok == 0 && err != 1072 {
            return Err(format!("DeleteService failed (err={err})"));
        }
    }
    Ok(())
}

/// Stops `AetherService` (and its `--service-child`) WITHOUT removing or disabling `AUTO_START`.
pub fn stop_service() -> Result<(), String> {
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_ALL_ACCESS);
        if scm.is_null() {
            let err = GetLastError();
            if err == ERROR_ACCESS_DENIED {
                return run_self_elevated_uac("--stop-service");
            }
            return Err(format!("OpenSCManagerW failed (err={err})"));
        }
        let name_w = to_wide(SERVICE_NAME);
        let svc = OpenServiceW(scm, name_w.as_ptr(), SERVICE_ALL_ACCESS);
        if svc.is_null() {
            let err = GetLastError();
            CloseHandle(scm as HANDLE);
            if err == ERROR_SERVICE_DOES_NOT_EXIST {
                return Ok(());
            }
            return Err(format!("OpenServiceW failed (err={err})"));
        }

        let mut status: SERVICE_STATUS = std::mem::zeroed();
        ControlService(svc, SERVICE_CONTROL_STOP, &mut status);
        for _ in 0..25 {
            let mut ssp: SERVICE_STATUS_PROCESS = std::mem::zeroed();
            let mut needed = 0;
            if QueryServiceStatusEx(
                svc,
                SC_STATUS_PROCESS_INFO,
                &mut ssp as *mut _ as *mut u8,
                std::mem::size_of::<SERVICE_STATUS_PROCESS>() as u32,
                &mut needed,
            ) != 0
                && ssp.dwCurrentState == SERVICE_STOPPED
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        CloseHandle(svc as HANDLE);
        CloseHandle(scm as HANDLE);
    }
    crate::win_backend::detach_virtual_display();
    Ok(())
}

/// Stops (if running), re-enables auto-start, and starts `AetherService` cleanly.
pub fn restart_service() -> Result<(), String> {
    unsafe {
        let scm = OpenSCManagerW(null(), null(), SC_MANAGER_ALL_ACCESS);
        if scm.is_null() {
            let err = GetLastError();
            if err == ERROR_ACCESS_DENIED {
                return run_self_elevated_uac("--restart-service");
            }
            return Err(format!("OpenSCManagerW failed (err={err})"));
        }
        let name_w = to_wide(SERVICE_NAME);
        let svc = OpenServiceW(scm, name_w.as_ptr(), SERVICE_ALL_ACCESS);
        if svc.is_null() {
            let err = GetLastError();
            CloseHandle(scm as HANDLE);
            if err == ERROR_SERVICE_DOES_NOT_EXIST {
                return install_and_start_service();
            }
            return Err(format!("OpenServiceW failed (err={err})"));
        }

        let mut status: SERVICE_STATUS = std::mem::zeroed();
        ControlService(svc, SERVICE_CONTROL_STOP, &mut status);
        for _ in 0..25 {
            let mut ssp: SERVICE_STATUS_PROCESS = std::mem::zeroed();
            let mut needed = 0;
            if QueryServiceStatusEx(
                svc,
                SC_STATUS_PROCESS_INFO,
                &mut ssp as *mut _ as *mut u8,
                std::mem::size_of::<SERVICE_STATUS_PROCESS>() as u32,
                &mut needed,
            ) != 0
                && ssp.dwCurrentState == SERVICE_STOPPED
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        CloseHandle(svc as HANDLE);
        CloseHandle(scm as HANDLE);
    }
    install_and_start_service()
}

fn run_self_elevated_uac(arg: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let verb = to_wide("runas");
    let file = to_wide(&exe.to_string_lossy());
    let params = to_wide(arg);

    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = SEE_MASK_NOCLOSEPROCESS;
    sei.lpVerb = verb.as_ptr();
    sei.lpFile = file.as_ptr();
    sei.lpParameters = params.as_ptr();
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
            return Err(format!("Thao tác service thất bại với mã lỗi {exit_code}."));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Session-0 Windows Service loop (spawns `--service-child` in active console session)
// ---------------------------------------------------------------------------

static SVC_STOP_REQUESTED: AtomicBool = AtomicBool::new(false);
static SVC_STATUS_HANDLE: Mutex<isize> = Mutex::new(0);

fn set_service_state(state: u32, exit_code: u32) {
    let handle = SVC_STATUS_HANDLE.lock().map(|g| *g).unwrap_or(0) as SERVICE_STATUS_HANDLE;
    if handle.is_null() {
        return;
    }
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: if state == SERVICE_RUNNING {
            0x01 | 0x04 | 0x80
        } else {
            0
        }, // STOP | SHUTDOWN | SESSIONCHANGE
        dwWin32ExitCode: exit_code,
        dwServiceSpecificExitCode: 0,
        dwCheckPoint: 0,
        dwWaitHint: 3000,
    };
    unsafe {
        SetServiceStatus(handle, &status);
    }
}

unsafe extern "system" fn service_ctrl_handler(
    control: u32,
    _event_type: u32,
    _event_data: *mut std::ffi::c_void,
    _context: *mut std::ffi::c_void,
) -> u32 {
    match control {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            set_service_state(SERVICE_STOP_PENDING, 0);
            SVC_STOP_REQUESTED.store(true, Ordering::SeqCst);
            0
        }
        SERVICE_CONTROL_INTERROGATE | SERVICE_CONTROL_SESSIONCHANGE => 0,
        _ => 120, // ERROR_CALL_NOT_IMPLEMENTED
    }
}

unsafe extern "system" fn service_main(_argc: u32, _argv: *mut *mut u16) {
    let name_w = to_wide(SERVICE_NAME);
    let handle = unsafe {
        RegisterServiceCtrlHandlerExW(name_w.as_ptr(), Some(service_ctrl_handler), null_mut())
    };
    if handle.is_null() {
        return;
    }
    if let Ok(mut g) = SVC_STATUS_HANDLE.lock() {
        *g = handle as isize;
    }

    set_service_state(SERVICE_START_PENDING, 0);
    set_service_state(SERVICE_RUNNING, 0);

    let stop_event = create_child_stop_event();
    let mut active_child: Option<(u32, HANDLE)> = None;

    while !SVC_STOP_REQUESTED.load(Ordering::SeqCst) {
        let console_sid = unsafe { WTSGetActiveConsoleSessionId() };

        // Check if current child exited or session changed
        if let Some((child_sid, proc_handle)) = active_child {
            let wait = unsafe { WaitForSingleObject(proc_handle, 0) };
            let exited = wait == WAIT_OBJECT_0;
            if exited || (console_sid != 0xFFFF_FFFF && console_sid != child_sid) {
                if !exited {
                    stop_child_gracefully(proc_handle, stop_event);
                } else {
                    unsafe { CloseHandle(proc_handle) };
                }
                active_child = None;
            }
        }

        if active_child.is_none() && console_sid != 0xFFFF_FFFF {
            if !stop_event.is_null() {
                unsafe { ResetEvent(stop_event) };
            }
            match spawn_system_child_in_session(console_sid) {
                Ok(proc_handle) => {
                    active_child = Some((console_sid, proc_handle));
                }
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(1000));
                    continue;
                }
            }
        }

        std::thread::sleep(Duration::from_millis(500));
    }

    if let Some((_, proc_handle)) = active_child {
        stop_child_gracefully(proc_handle, stop_event);
    }
    if !stop_event.is_null() {
        unsafe { CloseHandle(stop_event) };
    }
    aether_win_native::recover_orphaned_tablet_mode();
    crate::win_backend::detach_virtual_display();

    set_service_state(SERVICE_STOPPED, 0);
}

fn spawn_system_child_in_session(session_id: u32) -> Result<HANDLE, String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let mut cmd_line = to_wide(&format!("\"{}\" --service-child", exe.display()));
    let desktop_w = to_wide("winsta0\\default");

    unsafe {
        let mut self_token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &mut self_token) == 0 {
            return Err(format!("OpenProcessToken failed: {}", GetLastError()));
        }

        let mut dup_token: HANDLE = null_mut();
        let dup_ok = DuplicateTokenEx(
            self_token,
            TOKEN_ALL_ACCESS,
            null(),
            SecurityImpersonation,
            TokenPrimary,
            &mut dup_token,
        );
        CloseHandle(self_token);
        if dup_ok == 0 {
            return Err(format!("DuplicateTokenEx failed: {}", GetLastError()));
        }

        let mut sid = session_id;
        let set_ok = SetTokenInformation(
            dup_token,
            TokenSessionId,
            &mut sid as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        );
        if set_ok == 0 {
            let err = GetLastError();
            CloseHandle(dup_token);
            return Err(format!("SetTokenInformation(TokenSessionId) failed: {err}"));
        }

        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        si.lpDesktop = desktop_w.as_ptr() as *mut u16;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();

        let created = CreateProcessAsUserW(
            dup_token,
            null(),
            cmd_line.as_mut_ptr(),
            null(),
            null(),
            0,
            CREATE_NO_WINDOW,
            null(),
            null(),
            &si,
            &mut pi,
        );
        CloseHandle(dup_token);
        if created == 0 {
            return Err(format!("CreateProcessAsUserW failed: {}", GetLastError()));
        }

        CloseHandle(pi.hThread);
        Ok(pi.hProcess)
    }
}

/// Runs the Windows Service Control Dispatcher (`--service`).
pub fn run_windows_service() -> anyhow::Result<()> {
    let name_w = to_wide(SERVICE_NAME);
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: name_w.as_ptr() as *mut u16,
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW {
            lpServiceName: null_mut(),
            lpServiceProc: None,
        },
    ];
    let ok = unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) };
    if ok == 0 {
        anyhow::bail!("StartServiceCtrlDispatcherW failed ({})", unsafe {
            GetLastError()
        });
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Session-1 `SYSTEM` Host Child + Named Pipe IPC (`--service-child`)
// ---------------------------------------------------------------------------

fn default_service_config() -> HostServiceConfig {
    let host_name = std::env::var("COMPUTERNAME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Aether-Windows-Host".into());
    let device_id = format!("aether-win-{}", host_name.to_ascii_lowercase());
    HostServiceConfig {
        device_id,
        device_name: host_name,
        signal_url: DEFAULT_SIGNAL_URL.to_string(),
        stun_url: DEFAULT_STUN_ADDR.to_string(),
        auth_token: None,
        host_config: HostConfig::default(),
    }
}

fn load_or_init_service_config(path: &Path) -> HostServiceConfig {
    if let Some(cfg) = HostServiceConfig::load_from_file(path) {
        return cfg;
    }
    let cfg = default_service_config();
    let _ = cfg.save_to_file(path);
    cfg
}

fn build_runtime_options(cfg: &HostServiceConfig, bind_addr: SocketAddr) -> HostRuntimeOptions {
    let signaling = cfg
        .auth_token
        .as_ref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|token| SignalingEndpointConfig {
            signal_url: cfg.signal_url.clone(),
            stun_addr: cfg.stun_url.clone(),
            auth_token: token.to_string(),
            device_id: cfg.device_id.clone(),
            device_name: cfg.device_name.clone(),
        });
    HostRuntimeOptions {
        bind_addr,
        device_id: cfg.device_id.clone(),
        device_name: cfg.device_name.clone(),
        signaling,
        config_path: None,
        initial_config: cfg.host_config.clone(),
    }
}

fn create_pipe_instance(
    first: bool,
) -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
    // Allow LocalSystem (SY), Built-in Administrators (BA), and Authenticated Users (AU)
    let sddl = to_wide("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;AU)");
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1, // SDDL_REVISION_1
            &mut sd,
            null_mut(),
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }

    let mut sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd,
        bInheritHandle: 0,
    };

    let mut opts = ServerOptions::new();
    opts.first_pipe_instance(first);
    let res = unsafe {
        opts.create_with_security_attributes_raw(
            HOST_PIPE_NAME,
            &mut sa as *mut SECURITY_ATTRIBUTES as *mut std::ffi::c_void,
        )
    };
    unsafe {
        LocalFree(sd as HLOCAL);
    }
    res
}

/// Runs `aether-host` in the active console session with `SYSTEM` privileges and Named Pipe IPC.
pub fn run_service_child() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()))
        .init();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    rt.block_on(async_service_child())
}

async fn async_service_child() -> anyhow::Result<()> {
    let cfg_path = HostServiceConfig::default_path();
    let shared_cfg = Arc::new(Mutex::new(load_or_init_service_config(&cfg_path)));
    let bind_addr: SocketAddr = "0.0.0.0:48000".parse()?;

    let (ev_bcast_tx, _) = broadcast::channel::<HostEvent>(128);
    let last_ready: Arc<Mutex<Option<HostEvent>>> = Arc::new(Mutex::new(None));
    let (restart_tx, mut restart_rx) = mpsc::unbounded_channel::<()>();

    let (pipe_cmd_tx, mut pipe_cmd_rx) = mpsc::unbounded_channel::<HostCommand>();
    let (child_stop_tx, mut child_stop_rx) = mpsc::unbounded_channel::<()>();

    // Wait on the SCM-owned named stop event so `--service-child` shuts down gracefully
    // and runs RAII cleanup (`TabletModeGuard`, `WinVirtualDisplay`) before exiting.
    let _stop_watcher = std::thread::Builder::new()
        .name("aether-service-stop-watcher".into())
        .spawn(move || {
            let name_w = to_wide(CHILD_STOP_EVENT_NAME);
            let ev = unsafe { OpenEventW(EVENT_SYNCHRONIZE, 0, name_w.as_ptr()) };
            if !ev.is_null() {
                unsafe {
                    WaitForSingleObject(ev, INFINITE);
                    CloseHandle(ev);
                }
                let _ = child_stop_tx.send(());
            }
        });

    // Spawn Named Pipe IPC server
    let pipe_bcast = ev_bcast_tx.clone();
    let pipe_last_ready = Arc::clone(&last_ready);
    tokio::spawn(async move {
        let mut first = true;
        loop {
            let server = match create_pipe_instance(first) {
                Ok(s) => {
                    first = false;
                    s
                }
                Err(e) => {
                    warn!("Failed to create Named Pipe {HOST_PIPE_NAME}: {e}");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
            };
            if let Err(e) = server.connect().await {
                warn!("Named Pipe connect error: {e}");
                continue;
            }
            let (read_half, mut write_half) = tokio::io::split(server);
            let mut ev_rx = pipe_bcast.subscribe();
            let snapshot_ready = pipe_last_ready.lock().ok().and_then(|g| g.clone());
            let cmd_tx = pipe_cmd_tx.clone();

            tokio::spawn(async move {
                if let Some(ev) = snapshot_ready {
                    if let Ok(line) = serde_json::to_string(&ev) {
                        let _ = write_half.write_all(format!("{line}\n").as_bytes()).await;
                    }
                }
                let mut reader = BufReader::new(read_half).lines();
                loop {
                    tokio::select! {
                        res = reader.next_line() => {
                            match res {
                                Ok(Some(line)) => {
                                    let trimmed = line.trim();
                                    if !trimmed.is_empty() {
                                        if let Ok(cmd) = serde_json::from_str::<HostCommand>(trimmed) {
                                            let _ = cmd_tx.send(cmd);
                                        }
                                    }
                                }
                                _ => break,
                            }
                        }
                        ev = ev_rx.recv() => {
                            if let Ok(ev) = ev {
                                if let Ok(line) = serde_json::to_string(&ev) {
                                    if write_half.write_all(format!("{line}\n").as_bytes()).await.is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            });
        }
    });

    // Host supervisor loop: keeps `run_host` alive and restarts cleanly when identity/signaling changes
    let mut exiting_gracefully = false;
    while !exiting_gracefully {
        let current_cfg = shared_cfg
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| default_service_config());
        let opts = build_runtime_options(&current_cfg, bind_addr);

        let (host_ev_tx, mut host_ev_rx) = mpsc::unbounded_channel::<HostEvent>();
        let (host_cmd_tx, host_cmd_rx) = mpsc::unbounded_channel::<HostCommand>();
        let sink = channel_sink(host_ev_tx);

        let (host_done_tx, mut host_done_rx) = tokio::sync::oneshot::channel::<()>();
        let host_thread = std::thread::Builder::new()
            .name("aether-service-host".into())
            .spawn(move || {
                match tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => {
                        if let Err(e) = rt.block_on(run_host(opts, sink, host_cmd_rx)) {
                            error!("Service run_host exited with error: {e:#}");
                        }
                    }
                    Err(e) => error!("Failed to build Tokio runtime for service host: {e}"),
                }
                let _ = host_done_tx.send(());
            })?;

        let ev_bcast_fwd = ev_bcast_tx.clone();
        let last_ready_fwd = Arc::clone(&last_ready);
        let forward_task = tokio::spawn(async move {
            while let Some(ev) = host_ev_rx.recv().await {
                if matches!(ev, HostEvent::Ready { .. }) {
                    if let Ok(mut g) = last_ready_fwd.lock() {
                        *g = Some(ev.clone());
                    }
                }
                let _ = ev_bcast_fwd.send(ev);
            }
        });

        let mut need_restart = false;
        while !need_restart {
            tokio::select! {
                Some(cmd) = pipe_cmd_rx.recv() => {
                    match cmd {
                        HostCommand::UpdateServiceConfig { config } => {
                            let new_cfg = *config;
                            let _ = new_cfg.save_to_file(&cfg_path);
                            let identity_changed = shared_cfg.lock().map(|old| {
                                old.device_id != new_cfg.device_id
                                    || old.device_name != new_cfg.device_name
                                    || old.signal_url != new_cfg.signal_url
                                    || old.stun_url != new_cfg.stun_url
                                    || old.auth_token != new_cfg.auth_token
                            }).unwrap_or(true);
                            if let Ok(mut g) = shared_cfg.lock() {
                                *g = new_cfg.clone();
                            }
                            if identity_changed {
                                info!("Service identity/signaling changed; restarting run_host");
                                let _ = host_cmd_tx.send(HostCommand::Shutdown);
                                need_restart = true;
                            } else {
                                let _ = host_cmd_tx.send(HostCommand::UpdateConfig {
                                    config: Box::new(new_cfg.host_config),
                                });
                            }
                        }
                        HostCommand::UpdateConfig { config } => {
                            if let Ok(mut g) = shared_cfg.lock() {
                                g.host_config = (*config).clone();
                                let _ = g.save_to_file(&cfg_path);
                            }
                            let _ = host_cmd_tx.send(HostCommand::UpdateConfig { config });
                        }
                        HostCommand::Shutdown => {
                            // Keep service alive; ignore UI shutdown in service mode
                        }
                        other => {
                            let _ = host_cmd_tx.send(other);
                        }
                    }
                }
                Some(()) = child_stop_rx.recv() => {
                    info!("Service stop event signaled; shutting down host child gracefully");
                    let _ = host_cmd_tx.send(HostCommand::Shutdown);
                    exiting_gracefully = true;
                    need_restart = true;
                }
                Some(()) = restart_rx.recv() => {
                    let _ = host_cmd_tx.send(HostCommand::Shutdown);
                    need_restart = true;
                }
                _ = &mut host_done_rx => {
                    warn!("Service run_host exited unexpectedly; restarting in 1s");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    need_restart = true;
                }
            }
        }

        let _ = tokio::time::timeout(Duration::from_secs(2), async {
            let _ = host_done_rx.await;
        })
        .await;
        let _ = tokio::task::spawn_blocking(move || {
            let _ = host_thread.join();
        })
        .await;
        forward_task.abort();
        let _ = restart_tx;
    }

    aether_win_native::recover_orphaned_tablet_mode();
    crate::win_backend::detach_virtual_display();
    Ok(())
}
