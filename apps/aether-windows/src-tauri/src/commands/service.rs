use crate::host_ipc::spawn_host_event_listener;
use crate::platform;
use crate::state::{AppState, UiStateSnapshot};
use tauri::{AppHandle, State};

async fn wait_for_service_running(attempts: usize) {
    for _ in 0..attempts {
        if platform::is_service_running() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
}

async fn run_service_install(
    app_handle: &AppHandle,
    state: &State<'_, AppState>,
    success_log: &str,
) -> Result<UiStateSnapshot, String> {
    state.inner.lock().await.stop_host_process();
    if let Err(e) = platform::install_and_start_service() {
        let mut st = state.inner.lock().await;
        if let Some(tok) = st.saved_device_token.clone() {
            if let Some(ev_rx) = st.ensure_host_process(&tok) {
                spawn_host_event_listener(ev_rx, state.inner().clone(), app_handle.clone());
            }
        }
        st.last_error = Some(e.clone());
        st.log(e.clone());
        drop(st);
        state.emit_state(app_handle).await;
        return Err(e);
    }
    wait_for_service_running(20).await;
    let snap = {
        let mut st = state.inner.lock().await;
        if let Some(tok) = st.saved_device_token.clone() {
            if let Some(ev_rx) = st.ensure_host_process(&tok) {
                spawn_host_event_listener(ev_rx, state.inner().clone(), app_handle.clone());
            }
        }
        st.log(success_log);
        st.snapshot()
    };
    state.emit_state(app_handle).await;
    Ok(snap)
}

#[tauri::command]
pub async fn relaunch_as_admin(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.inner.lock().await.stop_host_process();
    if let Err(e) = crate::autostart::relaunch_as_admin() {
        let mut st = state.inner.lock().await;
        if let Some(tok) = st.saved_device_token.clone() {
            let _ = st.ensure_host_process(&tok);
        }
        st.last_error = Some(e.clone());
        st.log(e.clone());
        drop(st);
        state.emit_state(&app_handle).await;
        return Err(e);
    }
    app_handle.exit(0);
    Ok(())
}

#[tauri::command]
pub async fn setup_automatic_system(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<UiStateSnapshot, String> {
    {
        let mut st = state.inner.lock().await;
        st.onboarding_system_prompted = true;
        st.persist();
        st.stop_host_process();
    }
    if let Err(e) = crate::autostart::set_auto_start_with_mode(true, true) {
        state
            .inner
            .lock()
            .await
            .log(format!("Không thể bật tự khởi động Admin: {e}"));
    } else {
        let mut st = state.inner.lock().await;
        st.auto_start = true;
        st.auto_start_admin = true;
        st.persist();
    }
    run_service_install(
        &app_handle,
        &state,
        "Đã bật chế độ tự động hoàn toàn (Service SYSTEM + Auto-start Admin)",
    )
    .await
}

#[tauri::command]
pub async fn dismiss_system_onboarding(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<UiStateSnapshot, String> {
    let snap = {
        let mut st = state.inner.lock().await;
        st.onboarding_system_prompted = true;
        st.persist();
        st.snapshot()
    };
    state.emit_state(&app_handle).await;
    Ok(snap)
}

#[tauri::command]
pub async fn install_system_service(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<UiStateSnapshot, String> {
    run_service_install(
        &app_handle,
        &state,
        "Đã cài đặt và khởi chạy AetherService (quyền SYSTEM)",
    )
    .await
}

#[tauri::command]
pub async fn restart_system_service(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<UiStateSnapshot, String> {
    state.inner.lock().await.stop_host_process();
    if let Err(e) = platform::restart_service() {
        let mut st = state.inner.lock().await;
        st.last_error = Some(e.clone());
        st.log(e.clone());
        drop(st);
        state.emit_state(&app_handle).await;
        return Err(e);
    }
    wait_for_service_running(20).await;
    let snap = {
        let mut st = state.inner.lock().await;
        if let Some(tok) = st.saved_device_token.clone() {
            if let Some(ev_rx) = st.ensure_host_process(&tok) {
                spawn_host_event_listener(ev_rx, state.inner().clone(), app_handle.clone());
            }
        }
        st.log("Đã khởi động lại và đồng bộ AetherService (SYSTEM)");
        st.snapshot()
    };
    state.emit_state(&app_handle).await;
    Ok(snap)
}

#[tauri::command]
pub async fn uninstall_system_service(
    app_handle: AppHandle,
    state: State<'_, AppState>,
) -> Result<UiStateSnapshot, String> {
    state.inner.lock().await.stop_host_process();
    if let Err(e) = platform::uninstall_service() {
        let mut st = state.inner.lock().await;
        st.last_error = Some(e.clone());
        st.log(e.clone());
        drop(st);
        state.emit_state(&app_handle).await;
        return Err(e);
    }
    let snap = {
        let mut st = state.inner.lock().await;
        if let Some(tok) = st.saved_device_token.clone() {
            if let Some(ev_rx) = st.ensure_host_process(&tok) {
                spawn_host_event_listener(ev_rx, state.inner().clone(), app_handle.clone());
            }
        }
        st.log("Đã gỡ bỏ AetherService hệ thống");
        st.snapshot()
    };
    state.emit_state(&app_handle).await;
    Ok(snap)
}

#[tauri::command]
pub async fn clear_logs(app_handle: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    {
        let mut st = state.inner.lock().await;
        st.logs.clear();
        crate::file_logger::clear_files();
        st.log("Đã xóa nhật ký kết nối (RAM + file .log)");
    }
    state.emit_state(&app_handle).await;
    Ok(())
}

#[tauri::command]
pub async fn get_log_file_path() -> Result<Option<String>, String> {
    Ok(crate::file_logger::current_log_path().map(|p| p.display().to_string()))
}

#[tauri::command]
pub async fn open_log_file() -> Result<(), String> {
    let path = crate::file_logger::current_log_path()
        .ok_or_else(|| "Chưa khởi tạo file log.".to_string())?;
    if !path.exists() {
        crate::file_logger::append_line("--- Aether log created ---");
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .args(["-R", &path.to_string_lossy()])
            .spawn()
            .map_err(|e| format!("Không thể mở file log: {e}"))?;
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn()
            .map_err(|e| format!("Không thể mở file log: {e}"))?;
        return Ok(());
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    Err(format!("Đường dẫn file log: {}", path.display()))
}
