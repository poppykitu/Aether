use std::ffi::{c_char, c_void, CString};

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct AetherDisplaySpec {
    pub width: u32,
    pub height: u32,
    pub refresh_num: u32,
    pub refresh_den: u32,
    pub hdr: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct AetherClientInputEvent {
    pub kind: u8,
    pub button: u8,
    pub pressed: bool,
    pub extended: bool,
    pub scancode: u16,
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AetherCodec {
    Av1 = 0,
    Hevc = 1,
    H264 = 2,
}

#[repr(C)]
pub struct AetherCaptureCtx {
    _private: [u8; 0],
}
#[repr(C)]
pub struct AetherEncoderCtx {
    _private: [u8; 0],
}
#[repr(C)]
pub struct AetherRendererCtx {
    _private: [u8; 0],
}
#[repr(C)]
pub struct AetherAudioCtx {
    _private: [u8; 0],
}
#[repr(C)]
pub struct AetherAudioRenderCtx {
    _private: [u8; 0],
}

extern "C" {
    pub fn aether_vdd_attach(spec: *const AetherDisplaySpec) -> i32;
    pub fn aether_vdd_detach(display_id: u32) -> i32;
    pub fn aether_vdd_set_physical_monitors(enabled: bool) -> i32;

    pub fn aether_capture_create(output_index: u32) -> *mut AetherCaptureCtx;
    pub fn aether_capture_acquire_frame(
        ctx: *mut AetherCaptureCtx,
        timeout_ms: u32,
        out_d3d11_device: *mut *mut c_void,
        out_d3d11_texture: *mut *mut c_void,
        out_width: *mut u32,
        out_height: *mut u32,
    ) -> i32;
    pub fn aether_capture_release_frame(ctx: *mut AetherCaptureCtx);
    pub fn aether_capture_destroy(ctx: *mut AetherCaptureCtx);

    pub fn aether_encoder_is_supported(codec: AetherCodec) -> bool;
    pub fn aether_encoder_create(
        d3d11_device: *mut c_void,
        width: u32,
        height: u32,
        fps: u32,
        bitrate_kbps: u32,
        codec: AetherCodec,
        ten_bit: bool,
    ) -> *mut AetherEncoderCtx;
    pub fn aether_encoder_encode_d3d11(
        ctx: *mut AetherEncoderCtx,
        d3d11_texture: *mut c_void,
        pts_100ns: i64,
        force_keyframe: bool,
        out_buf: *mut u8,
        out_cap: u32,
    ) -> i32;
    pub fn aether_encoder_destroy(ctx: *mut AetherEncoderCtx);

    pub fn aether_decoder_is_supported(codec: AetherCodec) -> bool;
    pub fn aether_renderer_create(
        title: *const c_char,
        width: u32,
        height: u32,
        codec: AetherCodec,
    ) -> *mut AetherRendererCtx;
    pub fn aether_renderer_present_frame(
        ctx: *mut AetherRendererCtx,
        data: *const u8,
        len: u32,
    ) -> i32;
    pub fn aether_renderer_pump_events(ctx: *mut AetherRendererCtx) -> bool;
    pub fn aether_renderer_pop_input(
        ctx: *mut AetherRendererCtx,
        out_ev: *mut AetherClientInputEvent,
    ) -> bool;
    pub fn aether_renderer_destroy(ctx: *mut AetherRendererCtx);

    pub fn aether_input_init() -> i32;
    pub fn aether_input_mouse_rel(dx: i32, dy: i32);
    pub fn aether_input_mouse_abs(x_norm: u16, y_norm: u16);
    pub fn aether_input_mouse_button(button: u8, pressed: bool);
    pub fn aether_input_mouse_wheel(delta_x: i16, delta_y: i16);
    pub fn aether_input_key_scancode(scancode: u16, extended: bool, pressed: bool);
    pub fn aether_input_shutdown();

    pub fn aether_audio_loopback_create() -> *mut AetherAudioCtx;
    pub fn aether_audio_loopback_sample_rate(ctx: *mut AetherAudioCtx) -> u32;
    pub fn aether_audio_loopback_read_i16(
        ctx: *mut AetherAudioCtx,
        out_pcm: *mut i16,
        max_frames: u32,
    ) -> i32;
    pub fn aether_audio_loopback_destroy(ctx: *mut AetherAudioCtx);

    pub fn aether_audio_render_create(sample_rate: u32, channels: u16) -> *mut AetherAudioRenderCtx;
    pub fn aether_audio_render_write_i16(
        ctx: *mut AetherAudioRenderCtx,
        pcm: *const i16,
        frames: u32,
    ) -> i32;
    pub fn aether_audio_render_destroy(ctx: *mut AetherAudioRenderCtx);
}

/// Safe Rust wrapper for the Windows DXGI Desktop Duplication capturer.
pub struct DxgiCapture {
    ctx: *mut AetherCaptureCtx,
}

unsafe impl Send for DxgiCapture {}

impl DxgiCapture {
    pub fn new(output_index: u32) -> Option<Self> {
        let ctx = unsafe { aether_capture_create(output_index) };
        if ctx.is_null() {
            None
        } else {
            Some(Self { ctx })
        }
    }

    /// Acquires the next GPU texture frame (`(device_ptr, texture_ptr, width, height)`).
    /// Returns `Ok(None)` on timeout (screen unchanged).
    pub fn acquire_frame(&mut self, timeout_ms: u32) -> Result<Option<(*mut c_void, *mut c_void, u32, u32)>, i32> {
        let mut dev: *mut c_void = std::ptr::null_mut();
        let mut tex: *mut c_void = std::ptr::null_mut();
        let mut w = 0u32;
        let mut h = 0u32;
        let rc = unsafe {
            aether_capture_acquire_frame(self.ctx, timeout_ms, &mut dev, &mut tex, &mut w, &mut h)
        };
        match rc {
            0 => Ok(Some((dev, tex, w, h))),
            1 => Ok(None),
            err => Err(err),
        }
    }

    pub fn release_frame(&mut self) {
        unsafe { aether_capture_release_frame(self.ctx) };
    }
}

impl Drop for DxgiCapture {
    fn drop(&mut self) {
        unsafe { aether_capture_destroy(self.ctx) };
    }
}

/// Safe Rust wrapper for the Windows D3D11VA + DXGI SwapChain native viewport.
pub struct NativeRenderer {
    ctx: *mut AetherRendererCtx,
}

unsafe impl Send for NativeRenderer {}

impl NativeRenderer {
    pub fn new(title: &str, width: u32, height: u32, codec: AetherCodec) -> Option<Self> {
        let c_title = CString::new(title).ok()?;
        let ctx = unsafe { aether_renderer_create(c_title.as_ptr(), width, height, codec) };
        if ctx.is_null() {
            None
        } else {
            Some(Self { ctx })
        }
    }

    pub fn present_frame(&mut self, data: &[u8]) -> i32 {
        unsafe { aether_renderer_present_frame(self.ctx, data.as_ptr(), data.len() as u32) }
    }

    pub fn pump_events(&mut self) -> bool {
        unsafe { aether_renderer_pump_events(self.ctx) }
    }

    pub fn pop_input(&mut self) -> Option<AetherClientInputEvent> {
        let mut ev = AetherClientInputEvent {
            kind: 0,
            button: 0,
            pressed: false,
            extended: false,
            scancode: 0,
            x: 0,
            y: 0,
        };
        if unsafe { aether_renderer_pop_input(self.ctx, &mut ev) } {
            Some(ev)
        } else {
            None
        }
    }
}

impl Drop for NativeRenderer {
    fn drop(&mut self) {
        unsafe { aether_renderer_destroy(self.ctx) };
    }
}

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
}

unsafe impl Send for AudioPlayer {}

impl AudioPlayer {
    pub fn new(sample_rate: u32, channels: u16) -> Option<Self> {
        let ctx = unsafe { aether_audio_render_create(sample_rate, channels) };
        if ctx.is_null() {
            None
        } else {
            Some(Self { ctx })
        }
    }

    pub fn write_i16(&mut self, pcm: &[i16]) -> i32 {
        let frames = (pcm.len() / 2) as u32;
        unsafe { aether_audio_render_write_i16(self.ctx, pcm.as_ptr(), frames) }
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        unsafe { aether_audio_render_destroy(self.ctx) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vdd_and_input_symbols_link() {
        let spec = AetherDisplaySpec {
            width: 1920,
            height: 1080,
            refresh_num: 120,
            refresh_den: 1,
            hdr: false,
        };
        unsafe {
            assert_eq!(aether_vdd_attach(&spec), 1);
            assert_eq!(aether_input_init(), 0);
            aether_input_shutdown();
        }
    }
}
