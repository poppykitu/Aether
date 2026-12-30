use crate::ffi::AetherAudioRenderCtx;
#[cfg(target_os = "macos")]
use crate::ffi::{
    aether_mac_audio_render_create, aether_mac_audio_render_destroy,
    aether_mac_audio_render_write_i16,
};

/// Safe Rust wrapper for low-latency CoreAudio `AudioQueue` stereo PCM output.
pub struct AudioPlayer {
    ctx: *mut AetherAudioRenderCtx,
    channels: u16,
}

unsafe impl Send for AudioPlayer {}

impl AudioPlayer {
    pub fn new(sample_rate: u32, channels: u16) -> Option<Self> {
        let ch = channels.max(1);
        #[cfg(target_os = "macos")]
        {
            let ctx = unsafe { aether_mac_audio_render_create(sample_rate, ch) };
            if ctx.is_null() {
                None
            } else {
                Some(Self { ctx, channels: ch })
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (sample_rate, ch);
            None
        }
    }

    pub fn write_i16(&mut self, pcm: &[i16]) -> i32 {
        #[cfg(target_os = "macos")]
        {
            let frames = (pcm.len() / self.channels as usize) as u32;
            unsafe { aether_mac_audio_render_write_i16(self.ctx, pcm.as_ptr(), frames) }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (pcm, self.channels);
            -1
        }
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        if !self.ctx.is_null() {
            unsafe { aether_mac_audio_render_destroy(self.ctx) };
            self.ctx = std::ptr::null_mut();
        }
    }
}
