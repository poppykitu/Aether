mod audio;
mod ffi;
mod menu;
mod renderer;

pub use audio::AudioPlayer;
pub use ffi::{AetherClientInputEvent, AetherCodec};
pub use menu::{HudData, MacDisplayInfo, MenuAction, MenuState};
pub use renderer::NativeRenderer;

#[cfg(target_os = "macos")]
use ffi::{
    aether_mac_client_screen_size, aether_mac_clipboard_get_text, aether_mac_clipboard_set_text,
    aether_mac_decoder_is_supported, aether_mac_gamepad_rumble,
};
#[cfg(target_os = "macos")]
use std::ffi::{c_char, CString};

pub fn decoder_is_supported(codec: AetherCodec) -> bool {
    #[cfg(target_os = "macos")]
    {
        unsafe { aether_mac_decoder_is_supported(codec) }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = codec;
        false
    }
}

pub fn client_screen_size() -> (u32, u32) {
    #[cfg(target_os = "macos")]
    {
        let (mut w, mut h) = (1920u32, 1080u32);
        unsafe { aether_mac_client_screen_size(&mut w, &mut h) };
        if w == 0 || h == 0 {
            (1920, 1080)
        } else {
            (w, h)
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        (1920, 1080)
    }
}

pub fn gamepad_rumble(player_idx: u8, left_motor: u16, right_motor: u16) {
    #[cfg(target_os = "macos")]
    unsafe {
        aether_mac_gamepad_rumble(player_idx, left_motor, right_motor)
    };
    #[cfg(not(target_os = "macos"))]
    let _ = (player_idx, left_motor, right_motor);
}

pub fn clipboard_get_text() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let mut buf = vec![0u8; 16 * 1024];
        let n = unsafe {
            aether_mac_clipboard_get_text(buf.as_mut_ptr() as *mut c_char, buf.len() as u32)
        };
        if n > 0 {
            String::from_utf8(buf[..n as usize].to_vec()).ok()
        } else {
            None
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

pub fn clipboard_set_text(text: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        let Ok(cstr) = CString::new(text) else {
            return false;
        };
        unsafe { aether_mac_clipboard_set_text(cstr.as_ptr()) == 0 }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = text;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn h264_decoder_and_screen_size_work_on_macos() {
        #[cfg(target_os = "macos")]
        {
            assert!(decoder_is_supported(AetherCodec::H264));
            assert!(!decoder_is_supported(AetherCodec::Av1));
            let (w, h) = client_screen_size();
            assert!(w > 0 && h > 0);
        }
    }
}
