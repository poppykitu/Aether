pub mod autostart;
#[cfg(target_os = "macos")]
pub mod autostart_mac;
#[cfg(target_os = "windows")]
pub mod autostart_win;
pub mod commands;
pub mod file_logger;
pub mod host_ipc;
pub mod oauth;
pub mod platform;
pub mod single_instance;
pub mod state;
mod state_host;
mod state_inner;
mod state_types;
pub mod tray;

use state::AppState;
use tauri::{Manager, WindowEvent};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _single_instance_guard = match single_instance::acquire_or_focus_existing() {
        Some(guard) => guard,
        None => return,
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let app_state = AppState::load_for_app(app.handle());
            app.manage(app_state);
            if let Err(e) = tray::setup_tray(app) {
                eprintln!("Warning: tray setup failed: {e}");
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let hide_to_tray = window
                    .app_handle()
                    .try_state::<AppState>()
                    .and_then(|st| st.inner.try_lock().ok().map(|g| g.minimize_to_tray))
                    .unwrap_or(true);
                if hide_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::restore_session,
            commands::start_login_qr,
            commands::cancel_login_qr,
            commands::start_google_login,
            commands::cancel_google_login,
            commands::dev_login,
            commands::sign_out,
            commands::refresh_devices,
            commands::create_pair_qr,
            commands::clear_pair_qr,
            commands::create_invite,
            commands::update_settings,
            commands::relaunch_as_admin,
            commands::setup_automatic_system,
            commands::dismiss_system_onboarding,
            commands::install_system_service,
            commands::restart_system_service,
            commands::uninstall_system_service,
            commands::respond_approval,
            commands::disconnect_active_session,
            commands::connect_device,
            commands::disconnect_client,
            commands::list_invites,
            commands::revoke_invite,
            commands::remove_trusted_device,
            commands::list_displays,
            commands::toggle_host,
            commands::regenerate_lan_pin,
            commands::probe_network_quality,
            commands::clear_logs,
            commands::open_log_file,
            commands::get_log_file_path,
            commands::get_app_version,
            commands::check_for_update,
            commands::download_and_install_update,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Aether Tauri v2 application")
        .run(|app_handle, event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen {
                has_visible_windows, ..
            } = event
            {
                if !has_visible_windows {
                    if let Some(window) = app_handle.get_webview_window("main") {
                        let _ = window.unminimize();
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                }
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app_handle, event);
        });
}
