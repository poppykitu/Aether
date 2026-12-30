use crate::ffi::*;
use std::ffi::{c_void, CString};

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

    pub fn acquire_frame(
        &mut self,
        timeout_ms: u32,
    ) -> Result<Option<(*mut c_void, *mut c_void, u32, u32)>, i32> {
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

    pub fn desktop_rect(&self) -> Option<(i32, i32, i32, i32)> {
        let (mut l, mut t, mut r, mut b) = (0i32, 0i32, 0i32, 0i32);
        if unsafe { aether_capture_get_desktop_rect(self.ctx, &mut l, &mut t, &mut r, &mut b) } {
            Some((l, t, r, b))
        } else {
            None
        }
    }

    pub fn take_cursor_shape(&self, last_gen: &mut u64) -> Option<(u32, u32, u32, u32, Vec<u8>)> {
        let mut w = 0u32;
        let mut h = 0u32;
        let mut hx = 0u32;
        let mut hy = 0u32;
        let mut buf = vec![0u8; 64 * 64 * 4];
        let rc = unsafe {
            aether_capture_take_cursor_shape(
                self.ctx,
                last_gen,
                &mut w,
                &mut h,
                &mut hx,
                &mut hy,
                buf.as_mut_ptr(),
                buf.len() as u32,
            )
        };
        if rc == 1 && w > 0 && h > 0 {
            let len = (w as usize) * (h as usize) * 4;
            if len <= buf.len() {
                buf.truncate(len);
                return Some((w, h, hx, hy, buf));
            }
        }
        None
    }

    pub fn rebind(&mut self) -> Result<(), i32> {
        let rc = unsafe { aether_capture_rebind(self.ctx) };
        if rc == 0 {
            Ok(())
        } else {
            Err(rc)
        }
    }

    pub fn repeat_last_frame(&mut self) -> Option<(*mut c_void, *mut c_void, u32, u32)> {
        let mut dev: *mut c_void = std::ptr::null_mut();
        let mut tex: *mut c_void = std::ptr::null_mut();
        let mut w = 0u32;
        let mut h = 0u32;
        let rc = unsafe {
            aether_capture_repeat_last_frame(self.ctx, &mut dev, &mut tex, &mut w, &mut h)
        };
        if rc == 0 && !dev.is_null() && !tex.is_null() && w > 0 && h > 0 {
            Some((dev, tex, w, h))
        } else {
            None
        }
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
            gp_buttons: 0,
            gp_lt: 0,
            gp_rt: 0,
            gp_lx: 0,
            gp_ly: 0,
            gp_rx: 0,
            gp_ry: 0,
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

/// Safe RAII wrapper for the hardware video encoder (`NVENC` / HW MFT).
pub struct VideoEncoder {
    ctx: *mut AetherEncoderCtx,
}

unsafe impl Send for VideoEncoder {}

impl VideoEncoder {
    pub fn is_supported(codec: AetherCodec) -> bool {
        unsafe { aether_encoder_is_supported(codec) }
    }

    /// # Safety
    /// `d3d11_device` must be a valid non-null `ID3D11Device*` pointer.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn new_scaled(
        d3d11_device: *mut c_void,
        in_width: u32,
        in_height: u32,
        out_width: u32,
        out_height: u32,
        fps: u32,
        bitrate_kbps: u32,
        codec: AetherCodec,
        ten_bit: bool,
    ) -> Option<Self> {
        let ctx = aether_encoder_create_scaled(
            d3d11_device,
            in_width,
            in_height,
            out_width,
            out_height,
            fps,
            bitrate_kbps,
            codec,
            ten_bit,
        );
        if ctx.is_null() {
            None
        } else {
            Some(Self { ctx })
        }
    }

    /// # Safety
    /// `d3d11_device` must be a valid non-null `ID3D11Device*` pointer.
    pub unsafe fn new(
        d3d11_device: *mut c_void,
        width: u32,
        height: u32,
        fps: u32,
        bitrate_kbps: u32,
        codec: AetherCodec,
        ten_bit: bool,
    ) -> Option<Self> {
        Self::new_scaled(d3d11_device, width, height, width, height, fps, bitrate_kbps, codec, ten_bit)
    }

    /// # Safety
    /// `d3d11_texture` must be a valid `ID3D11Texture2D*` belonging to the encoder's D3D11 device.
    pub unsafe fn encode_d3d11(
        &mut self,
        d3d11_texture: *mut c_void,
        pts_100ns: i64,
        force_keyframe: bool,
        out_buf: &mut [u8],
    ) -> i32 {
        aether_encoder_encode_d3d11(
            self.ctx,
            d3d11_texture,
            pts_100ns,
            force_keyframe,
            out_buf.as_mut_ptr(),
            out_buf.len() as u32,
        )
    }

    pub fn set_bitrate(&mut self, bitrate_kbps: u32) -> i32 {
        unsafe { aether_encoder_set_bitrate(self.ctx, bitrate_kbps) }
    }
}

impl Drop for VideoEncoder {
    fn drop(&mut self) {
        if !self.ctx.is_null() {
            unsafe { aether_encoder_destroy(self.ctx) };
            self.ctx = std::ptr::null_mut();
        }
    }
}
