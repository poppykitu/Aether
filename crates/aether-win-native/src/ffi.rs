use std::ffi::{c_char, c_void};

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
