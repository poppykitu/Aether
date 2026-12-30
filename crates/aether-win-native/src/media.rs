use crate::ffi::*;
use std::ffi::{c_char, CString};

pub struct AudioLoopback {
    ctx: *mut AetherAudioCtx,
}

unsafe impl Send for AudioLoopback {}

impl AudioLoopback {
    pub fn new() -> Option<Self> {
        let ctx = unsafe { aether_audio_loopback_create() };
        if ctx.is_null() {
            None
        } else {
            Some(Self { ctx })
        }
    }

    pub fn sample_rate(&self) -> u32 {
        unsafe { aether_audio_loopback_sample_rate(self.ctx) }
    }

    pub fn read_i16(&mut self, out_pcm: &mut [i16]) -> i32 {
        let max_frames = (out_pcm.len() / 2) as u32;
        unsafe { aether_audio_loopback_read_i16(self.ctx, out_pcm.as_mut_ptr(), max_frames) }
    }
}

impl Drop for AudioLoopback {
    fn drop(&mut self) {
        unsafe { aether_audio_loopback_destroy(self.ctx) };
    }
}

pub struct AudioPlayer {
    ctx: *mut AetherAudioRenderCtx,
    channels: u16,
}

unsafe impl Send for AudioPlayer {}

impl AudioPlayer {
    pub fn new(sample_rate: u32, channels: u16) -> Option<Self> {
        let ch = channels.max(1);
        let ctx = unsafe { aether_audio_render_create(sample_rate, ch) };
        if ctx.is_null() {
            None
        } else {
            Some(Self { ctx, channels: ch })
        }
    }

    pub fn new_for_virtual_mic(
        sample_rate: u32,
        channels: u16,
        preferred_device: &str,
    ) -> Option<(Self, String)> {
        let ch = channels.max(1);
        let pref = preferred_device.trim();
        let c_pref = if pref.is_empty() {
            None
        } else {
            CString::new(pref).ok()
        };
        let mut name_buf = vec![0u8; 512];
        let ctx = unsafe {
            aether_audio_render_create_for_device(
                sample_rate,
                ch,
                c_pref.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                true,
                name_buf.as_mut_ptr() as *mut c_char,
                name_buf.len() as u32,
            )
        };
        if ctx.is_null() {
            return None;
        }
        let end = name_buf
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(name_buf.len());
        let selected = String::from_utf8_lossy(&name_buf[..end]).into_owned();
        Some((Self { ctx, channels: ch }, selected))
    }

    pub fn write_i16(&mut self, pcm: &[i16]) -> i32 {
        let frames = (pcm.len() / self.channels as usize) as u32;
        unsafe { aether_audio_render_write_i16(self.ctx, pcm.as_ptr(), frames) }
    }
}

pub fn list_render_devices_json() -> Option<String> {
    let mut buf = vec![0u8; 16 * 1024];
    let len = unsafe { aether_audio_list_render_devices(buf.as_mut_ptr() as *mut c_char, buf.len() as u32) };
    if len <= 0 {
        return None;
    }
    let slice = &buf[..(len as usize).min(buf.len())];
    String::from_utf8(slice.to_vec()).ok()
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        unsafe { aether_audio_render_destroy(self.ctx) };
    }
}

pub struct MicCapture {
    ctx: *mut AetherAudioCtx,
}

unsafe impl Send for MicCapture {}

impl MicCapture {
    pub fn new() -> Option<Self> {
        let ctx = unsafe { aether_audio_mic_create() };
        if ctx.is_null() {
            None
        } else {
            Some(Self { ctx })
        }
    }

    pub fn read_i16(&mut self, out_pcm: &mut [i16]) -> i32 {
        let max_frames = (out_pcm.len() / 2) as u32;
        unsafe { aether_audio_loopback_read_i16(self.ctx, out_pcm.as_mut_ptr(), max_frames) }
    }
}

impl Drop for MicCapture {
    fn drop(&mut self) {
        unsafe { aether_audio_loopback_destroy(self.ctx) };
    }
}

pub fn clipboard_get_text() -> Option<String> {
    let mut buf = vec![0u8; 16 * 1024];
    let n = unsafe { aether_clipboard_get_text(buf.as_mut_ptr() as *mut c_char, buf.len() as u32) };
    if n > 0 {
        String::from_utf8(buf[..n as usize].to_vec()).ok()
    } else {
        None
    }
}

pub fn clipboard_set_text(text: &str) -> bool {
    let Ok(cstr) = CString::new(text) else {
        return false;
    };
    unsafe { aether_clipboard_set_text(cstr.as_ptr()) == 0 }
}
