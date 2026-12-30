#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    #[cfg(target_os = "windows")]
    if let Some(code) = aether_host::win_service::maybe_handle_cli_args() {
        std::process::exit(code);
    }
    aether_windows_lib::run();
}
