pub mod autostart;
pub mod commands;
pub mod host_ipc;
pub mod oauth;
pub mod single_instance;
pub mod state;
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
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                let hide_to_tray = window
                    .app_handle()
                    .try_state::<AppState>()
                    .and_then(|st| st.inner.try_lock().ok().map(|g| g.minimize_to_tray))
                    .unwrap_or(true);
                if hide_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                    if let Some(st) = window.app_handle().try_state::<AppState>() {
                        let app_state = st.inner().clone();
                        let handle = window.app_handle().clone();
                        tauri::async_runtime::spawn(commands::handle_window_focus(
                            app_state, handle, false,
                        ));
                    }
                }
            }
            WindowEvent::Focused(focused) => {
                if let Some(st) = window.app_handle().try_state::<AppState>() {
                    let app_state = st.inner().clone();
                    let handle = window.app_handle().clone();
                    let focused = *focused;
                    tauri::async_runtime::spawn(commands::handle_window_focus(
                        app_state, handle, focused,
                    ));
                }
            }
            _ => {}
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running Aether Tauri v2 application");
}
