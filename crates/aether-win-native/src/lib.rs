mod capture;
mod displays;
mod ffi;
mod input;
mod media;

pub use capture::{DxgiCapture, NativeRenderer, VideoEncoder};
pub use displays::{list_dxgi_displays, DxgiDisplayInfo};
pub use ffi::*;
pub use input::{
    client_screen_size, decoder_is_supported, gamepad_rumble, recover_orphaned_tablet_mode,
    InputInjector, TabletModeGuard, VirtualDisplay,
};
pub use media::{
    clipboard_get_text, clipboard_set_text, list_render_devices_json, AudioLoopback, AudioPlayer,
    MicCapture,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vdd_and_input_symbols_link() {
        unsafe {
            assert_eq!(aether_input_init(), 0);
            aether_input_shutdown();
        }
    }
}
