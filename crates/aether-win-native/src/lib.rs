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
    pub gp_buttons: u32,
    pub gp_lt: u16,
    pub gp_rt: u16,
    pub gp_lx: i16,
    pub gp_ly: i16,
    pub gp_rx: i16,
    pub gp_ry: i16,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AetherGamepadState {
    pub buttons: u32,
    pub left_trigger: u16,
    pub right_trigger: u16,
    pub thumb_lx: i16,
    pub thumb_ly: i16,
    pub thumb_rx: i16,
    pub thumb_ry: i16,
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
    pub fn aether_vdd_get_dxgi_output_index() -> i32;
    pub fn aether_vdd_get_desktop_rect(
        left: *mut i32,
        top: *mut i32,
        right: *mut i32,
        bottom: *mut i32,
    ) -> bool;
    pub fn aether_vdd_ping();
    pub fn aether_vdd_detach(display_id: u32) -> i32;
    pub fn aether_vdd_set_physical_monitors(enabled: bool) -> i32;
    pub fn aether_display_set_enabled(id_utf8: *const c_char, enabled: bool) -> i32;

    pub fn aether_list_displays(out_json_utf8: *mut c_char, out_cap: u32) -> i32;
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
    pub fn aether_capture_rebind(ctx: *mut AetherCaptureCtx) -> i32;
    pub fn aether_capture_repeat_last_frame(
        ctx: *mut AetherCaptureCtx,
        out_d3d11_device: *mut *mut c_void,
        out_d3d11_texture: *mut *mut c_void,
        out_width: *mut u32,
        out_height: *mut u32,
    ) -> i32;
    pub fn aether_capture_get_desktop_rect(
        ctx: *mut AetherCaptureCtx,
        left: *mut i32,
        top: *mut i32,
        right: *mut i32,
        bottom: *mut i32,
    ) -> bool;
    pub fn aether_capture_take_cursor_shape(
        ctx: *mut AetherCaptureCtx,
        in_out_gen: *mut u64,
        out_width: *mut u32,
        out_height: *mut u32,
        out_hotspot_x: *mut u32,
        out_hotspot_y: *mut u32,
        out_rgba: *mut u8,
        out_rgba_cap: u32,
    ) -> i32;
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
    pub fn aether_encoder_create_scaled(
        d3d11_device: *mut c_void,
        in_width: u32,
        in_height: u32,
        out_width: u32,
        out_height: u32,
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
    pub fn aether_encoder_set_bitrate(ctx: *mut AetherEncoderCtx, bitrate_kbps: u32) -> i32;
    pub fn aether_encoder_destroy(ctx: *mut AetherEncoderCtx);

    pub fn aether_decoder_is_supported(codec: AetherCodec) -> bool;
    pub fn aether_client_screen_size(out_w: *mut u32, out_h: *mut u32);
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
    pub fn aether_input_set_display_rect(left: i32, top: i32, right: i32, bottom: i32);
    pub fn aether_input_reset_display_rect();
    pub fn aether_input_mouse_rel(dx: i32, dy: i32);
    pub fn aether_input_mouse_abs(x_norm: u16, y_norm: u16);
    pub fn aether_input_touch(pointer_id: u32, x_norm: u16, y_norm: u16, phase: u8);
    pub fn aether_input_mouse_button(button: u8, pressed: bool);
    pub fn aether_input_mouse_wheel(delta_x: i16, delta_y: i16);
    pub fn aether_input_key_scancode(scancode: u16, extended: bool, pressed: bool);
    pub fn aether_input_shutdown();

    pub fn aether_client_gamepad_poll(player_idx: u8, out_state: *mut AetherGamepadState) -> bool;
    pub fn aether_client_gamepad_rumble(player_idx: u8, left_motor: u16, right_motor: u16);

    pub fn aether_audio_loopback_create() -> *mut AetherAudioCtx;
    pub fn aether_audio_loopback_sample_rate(ctx: *mut AetherAudioCtx) -> u32;
    pub fn aether_audio_loopback_read_i16(
        ctx: *mut AetherAudioCtx,
        out_pcm: *mut i16,
        max_frames: u32,
    ) -> i32;
    pub fn aether_audio_loopback_destroy(ctx: *mut AetherAudioCtx);

    pub fn aether_audio_render_create(sample_rate: u32, channels: u16)
        -> *mut AetherAudioRenderCtx;
    pub fn aether_audio_render_create_for_device(
        sample_rate: u32,
        channels: u16,
        preferred_name_utf8: *const c_char,
        virtual_cable_only: bool,
        out_selected_name_utf8: *mut c_char,
        out_name_cap: u32,
    ) -> *mut AetherAudioRenderCtx;
    pub fn aether_audio_list_render_devices(out_json_utf8: *mut c_char, out_cap: u32) -> i32;
    pub fn aether_audio_render_write_i16(
        ctx: *mut AetherAudioRenderCtx,
        pcm: *const i16,
        frames: u32,
    ) -> i32;
    pub fn aether_audio_render_destroy(ctx: *mut AetherAudioRenderCtx);

    pub fn aether_audio_mic_create() -> *mut AetherAudioCtx;
    pub fn aether_clipboard_get_text(out_utf8: *mut c_char, cap: u32) -> i32;
    pub fn aether_clipboard_set_text(utf8_text: *const c_char) -> i32;
    pub fn aether_tablet_mode_apply() -> bool;
    pub fn aether_tablet_mode_restore();
    pub fn aether_tablet_mode_recover_if_orphaned();
}

/// Restores Windows Tablet Mode / ConvertibleSlateMode registry keys if an orphaned
/// crash-recovery journal is present on disk from a prior terminated host process.
pub fn recover_orphaned_tablet_mode() {
    unsafe { aether_tablet_mode_recover_if_orphaned() };
}

/// RAII guard that forces Windows Tablet/Touch registry settings (HKCU + HKLM ConvertibleSlateMode)
/// while a session is active and automatically restores original values on drop.
pub struct TabletModeGuard {
    active: bool,
}

impl TabletModeGuard {
    pub fn acquire() -> Self {
        let active = unsafe { aether_tablet_mode_apply() };
        Self { active }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }
}

impl Drop for TabletModeGuard {
    fn drop(&mut self) {
        if self.active {
            unsafe { aether_tablet_mode_restore() };
            self.active = false;
        }
    }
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

    /// Returns the captured monitor's virtual desktop coordinates `(left, top, right, bottom)`.
    pub fn desktop_rect(&self) -> Option<(i32, i32, i32, i32)> {
        let (mut l, mut t, mut r, mut b) = (0i32, 0i32, 0i32, 0i32);
        if unsafe { aether_capture_get_desktop_rect(self.ctx, &mut l, &mut t, &mut r, &mut b) } {
            Some((l, t, r, b))
        } else {
            None
        }
    }

    /// Returns a newly captured RGBA32 cursor shape `(width, height, hotspot_x, hotspot_y, rgba)`
    /// whenever the host cursor icon changes (generation > `*last_gen`).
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

    /// Rebinds `IDXGIOutputDuplication` on the existing `ID3D11Device` after a desktop switch
    /// (`Default <-> Winlogon`). Returns `Ok(())` when resolution & device remain unchanged.
    pub fn rebind(&mut self) -> Result<(), i32> {
        let rc = unsafe { aether_capture_rebind(self.ctx) };
        if rc == 0 {
            Ok(())
        } else {
            Err(rc)
        }
    }

    /// Returns the last captured GPU texture frame so static screens (UAC / Lock Screen)
    /// can flush async MFT buffers or heal packet loss with a fresh IDR keyframe.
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

    /// Opens a WASAPI render endpoint targeting a virtual audio cable (e.g. VB-CABLE `CABLE Input`).
    /// When `preferred_device` is empty, auto-detects active virtual cables and returns `None`
    /// if none exist (never falls back to physical speakers).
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
            std::ffi::CString::new(pref).ok()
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

/// Enables or disables a single physical monitor identified by `<adapterLow>_<adapterHigh>_<targetId>`.
pub fn set_display_enabled(id: &str, enabled: bool) -> Result<(), i32> {
    let c_id = CString::new(id).map_err(|_| -1)?;
    let rc = unsafe { aether_display_set_enabled(c_id.as_ptr(), enabled) };
    if rc == 0 {
        Ok(())
    } else {
        Err(rc)
    }
}

/// Returns active Windows DXGI display outputs as a JSON array string.
pub fn list_displays_json() -> Option<String> {
    let mut buf = vec![0u8; 16 * 1024];
    let len = unsafe { aether_list_displays(buf.as_mut_ptr() as *mut c_char, buf.len() as u32) };
    if len <= 0 {
        return None;
    }
    let slice = &buf[..(len as usize).min(buf.len())];
    String::from_utf8(slice.to_vec()).ok()
}

/// Returns active Windows WASAPI render devices as JSON string.
pub fn list_render_devices_json() -> Option<String> {
    let mut buf = vec![0u8; 16 * 1024];
    let len = unsafe {
        aether_audio_list_render_devices(buf.as_mut_ptr() as *mut c_char, buf.len() as u32)
    };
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
        Self::new_scaled(
            d3d11_device,
            width,
            height,
            width,
            height,
            fps,
            bitrate_kbps,
            codec,
            ten_bit,
        )
    }

    /// Encodes a GPU `ID3D11Texture2D` into `out_buf`. Returns encoded byte count (`>= 0`) or negative error.
    ///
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

/// Safe RAII wrapper for a SudoMaker Virtual Display (`IddCx` / `SudoVDA`).
pub struct VirtualDisplay {
    display_id: u32,
}

impl VirtualDisplay {
    pub fn attach(spec: &AetherDisplaySpec) -> Result<Self, i32> {
        let rc = unsafe { aether_vdd_attach(spec) };
        if rc > 0 {
            Ok(Self {
                display_id: rc as u32,
            })
        } else {
            Err(rc)
        }
    }

    pub fn display_id(&self) -> u32 {
        self.display_id
    }

    pub fn dxgi_output_index(&self) -> Option<u32> {
        let idx = unsafe { aether_vdd_get_dxgi_output_index() };
        if idx >= 0 {
            Some(idx as u32)
        } else {
            None
        }
    }

    pub fn desktop_rect(&self) -> Option<(i32, i32, i32, i32)> {
        let (mut l, mut t, mut r, mut b) = (0i32, 0i32, 0i32, 0i32);
        if unsafe { aether_vdd_get_desktop_rect(&mut l, &mut t, &mut r, &mut b) } {
            Some((l, t, r, b))
        } else {
            None
        }
    }

    pub fn ping(&self) {
        unsafe { aether_vdd_ping() };
    }
}

impl Drop for VirtualDisplay {
    fn drop(&mut self) {
        if self.display_id > 0 {
            unsafe {
                aether_input_reset_display_rect();
                aether_vdd_detach(self.display_id);
            }
        }
    }
}

/// Safe RAII wrapper for Windows `SendInput` initialization and injection.
pub struct InputInjector {
    _private: (),
}

impl InputInjector {
    pub fn init() -> Result<Self, i32> {
        let rc = unsafe { aether_input_init() };
        if rc == 0 {
            Ok(Self { _private: () })
        } else {
            Err(rc)
        }
    }

    pub fn set_display_rect(&self, left: i32, top: i32, right: i32, bottom: i32) {
        unsafe { aether_input_set_display_rect(left, top, right, bottom) };
    }

    pub fn reset_display_rect(&self) {
        unsafe { aether_input_reset_display_rect() };
    }

    pub fn mouse_rel(&self, dx: i32, dy: i32) {
        unsafe { aether_input_mouse_rel(dx, dy) };
    }

    pub fn mouse_abs(&self, x_norm: u16, y_norm: u16) {
        unsafe { aether_input_mouse_abs(x_norm, y_norm) };
    }

    pub fn touch(&self, pointer_id: u32, x_norm: u16, y_norm: u16, phase: u8) {
        unsafe { aether_input_touch(pointer_id, x_norm, y_norm, phase) };
    }

    pub fn mouse_button(&self, button: u8, pressed: bool) {
        unsafe { aether_input_mouse_button(button, pressed) };
    }

    pub fn mouse_wheel(&self, delta_x: i16, delta_y: i16) {
        unsafe { aether_input_mouse_wheel(delta_x, delta_y) };
    }

    pub fn key_scancode(&self, scancode: u16, extended: bool, pressed: bool) {
        unsafe { aether_input_key_scancode(scancode, extended, pressed) };
    }
}

impl Drop for InputInjector {
    fn drop(&mut self) {
        unsafe { aether_input_shutdown() };
    }
}

pub fn decoder_is_supported(codec: AetherCodec) -> bool {
    unsafe { aether_decoder_is_supported(codec) }
}

pub fn client_screen_size() -> (u32, u32) {
    let (mut w, mut h) = (1920u32, 1080u32);
    unsafe { aether_client_screen_size(&mut w, &mut h) };
    if w == 0 || h == 0 {
        (1920, 1080)
    } else {
        (w, h)
    }
}

pub fn gamepad_rumble(player_idx: u8, left_motor: u16, right_motor: u16) {
    unsafe { aether_client_gamepad_rumble(player_idx, left_motor, right_motor) };
}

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
