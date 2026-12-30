use crate::menu::{HudData, MenuState, RawDisplayInfo, RawMenuAction};
use std::ffi::c_char;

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
pub enum AetherCodec {
    Av1 = 0,
    Hevc = 1,
    H264 = 2,
}

#[repr(C)]
pub struct AetherRendererCtx {
    _private: [u8; 0],
}

#[repr(C)]
pub struct AetherAudioRenderCtx {
    _private: [u8; 0],
}

#[cfg(target_os = "macos")]
extern "C" {
    pub(crate) fn aether_mac_decoder_is_supported(codec: AetherCodec) -> bool;
    pub(crate) fn aether_mac_client_screen_size(out_w: *mut u32, out_h: *mut u32);
    pub(crate) fn aether_mac_renderer_create(
        title: *const c_char,
        width: u32,
        height: u32,
        codec: AetherCodec,
    ) -> *mut AetherRendererCtx;
    pub(crate) fn aether_mac_renderer_present_frame(
        ctx: *mut AetherRendererCtx,
        data: *const u8,
        len: u32,
    ) -> i32;
    pub(crate) fn aether_mac_renderer_pump_events(ctx: *mut AetherRendererCtx) -> bool;
    pub(crate) fn aether_mac_renderer_pop_input(
        ctx: *mut AetherRendererCtx,
        out_ev: *mut AetherClientInputEvent,
    ) -> bool;
    pub(crate) fn aether_mac_renderer_pop_menu_action(
        ctx: *mut AetherRendererCtx,
        out_action: *mut RawMenuAction,
    ) -> bool;
    pub(crate) fn aether_mac_renderer_set_menu_state(
        ctx: *mut AetherRendererCtx,
        state: *const MenuState,
    );
    pub(crate) fn aether_mac_renderer_set_displays(
        ctx: *mut AetherRendererCtx,
        items: *const RawDisplayInfo,
        count: u32,
    );
    pub(crate) fn aether_mac_renderer_update_hud(
        ctx: *mut AetherRendererCtx,
        data: *const HudData,
    );
    pub(crate) fn aether_mac_renderer_set_mouse_sensitivity(ctx: *mut AetherRendererCtx, sens: f32);
    pub(crate) fn aether_mac_renderer_set_mouse_lock(ctx: *mut AetherRendererCtx, locked: bool);
    pub(crate) fn aether_mac_renderer_set_keep_aspect(ctx: *mut AetherRendererCtx, keep: bool);
    pub(crate) fn aether_mac_renderer_resize_window(
        ctx: *mut AetherRendererCtx,
        width: u32,
        height: u32,
    );
    pub(crate) fn aether_mac_renderer_toggle_fullscreen(ctx: *mut AetherRendererCtx);
    pub(crate) fn aether_mac_renderer_set_title(ctx: *mut AetherRendererCtx, title: *const c_char);
    pub(crate) fn aether_mac_renderer_set_codec(ctx: *mut AetherRendererCtx, codec: AetherCodec);
    pub(crate) fn aether_mac_renderer_destroy(ctx: *mut AetherRendererCtx);

    pub(crate) fn aether_mac_audio_render_create(
        sample_rate: u32,
        channels: u16,
    ) -> *mut AetherAudioRenderCtx;
    pub(crate) fn aether_mac_audio_render_write_i16(
        ctx: *mut AetherAudioRenderCtx,
        pcm: *const i16,
        frames: u32,
    ) -> i32;
    pub(crate) fn aether_mac_audio_render_destroy(ctx: *mut AetherAudioRenderCtx);

    pub(crate) fn aether_mac_clipboard_get_text(out_utf8: *mut c_char, cap: u32) -> i32;
    pub(crate) fn aether_mac_clipboard_set_text(utf8_text: *const c_char) -> i32;
    pub(crate) fn aether_mac_gamepad_rumble(player_idx: u8, left_motor: u16, right_motor: u16);
}
