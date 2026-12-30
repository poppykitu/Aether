use crate::ffi::{AetherClientInputEvent, AetherCodec, AetherRendererCtx};
use crate::menu::{HudData, MacDisplayInfo, MenuAction, MenuState, RawDisplayInfo, RawMenuAction};
#[cfg(target_os = "macos")]
use crate::ffi::{
    aether_mac_renderer_create, aether_mac_renderer_destroy, aether_mac_renderer_pop_input,
    aether_mac_renderer_pop_menu_action, aether_mac_renderer_present_frame,
    aether_mac_renderer_pump_events, aether_mac_renderer_resize_window,
    aether_mac_renderer_set_codec, aether_mac_renderer_set_displays,
    aether_mac_renderer_set_keep_aspect, aether_mac_renderer_set_menu_state,
    aether_mac_renderer_set_mouse_lock, aether_mac_renderer_set_mouse_sensitivity,
    aether_mac_renderer_set_title, aether_mac_renderer_toggle_fullscreen,
    aether_mac_renderer_update_hud,
};
#[cfg(target_os = "macos")]
use std::ffi::CString;

/// Safe Rust wrapper for the macOS AppKit + Metal + VideoToolbox native viewport.
pub struct NativeRenderer {
    ctx: *mut AetherRendererCtx,
}

unsafe impl Send for NativeRenderer {}

impl NativeRenderer {
    pub fn new(title: &str, width: u32, height: u32, codec: AetherCodec) -> Option<Self> {
        #[cfg(target_os = "macos")]
        {
            let c_title = CString::new(title).ok()?;
            let ctx = unsafe { aether_mac_renderer_create(c_title.as_ptr(), width, height, codec) };
            if ctx.is_null() {
                None
            } else {
                Some(Self { ctx })
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (title, width, height, codec);
            None
        }
    }

    pub fn present_frame(&mut self, data: &[u8]) -> i32 {
        #[cfg(target_os = "macos")]
        {
            unsafe { aether_mac_renderer_present_frame(self.ctx, data.as_ptr(), data.len() as u32) }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = data;
            -1
        }
    }

    pub fn set_title(&mut self, title: &str) {
        #[cfg(target_os = "macos")]
        if let Ok(c_title) = CString::new(title) {
            unsafe { aether_mac_renderer_set_title(self.ctx, c_title.as_ptr()) };
        }
        #[cfg(not(target_os = "macos"))]
        let _ = title;
    }

    pub fn set_codec(&mut self, codec: AetherCodec) {
        #[cfg(target_os = "macos")]
        unsafe { aether_mac_renderer_set_codec(self.ctx, codec) };
        #[cfg(not(target_os = "macos"))]
        let _ = codec;
    }

    pub fn pump_events(&mut self) -> bool {
        #[cfg(target_os = "macos")]
        {
            unsafe { aether_mac_renderer_pump_events(self.ctx) }
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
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
        #[cfg(target_os = "macos")]
        {
            if unsafe { aether_mac_renderer_pop_input(self.ctx, &mut ev) } {
                return Some(ev);
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = &mut ev;
        None
    }

    pub fn pop_menu_action(&mut self) -> Option<MenuAction> {
        let mut raw = RawMenuAction::default();
        #[cfg(target_os = "macos")]
        if unsafe { aether_mac_renderer_pop_menu_action(self.ctx, &mut raw) } {
            return MenuAction::from_raw(raw);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = &mut raw;
        None
    }

    pub fn set_menu_state(&mut self, state: &MenuState) {
        #[cfg(target_os = "macos")]
        unsafe { aether_mac_renderer_set_menu_state(self.ctx, state) };
        #[cfg(not(target_os = "macos"))]
        let _ = state;
    }

    pub fn set_displays(&mut self, displays: &[MacDisplayInfo]) {
        #[cfg(target_os = "macos")]
        {
            let raw: Vec<RawDisplayInfo> = displays.iter().map(RawDisplayInfo::from).collect();
            let ptr = if raw.is_empty() { std::ptr::null() } else { raw.as_ptr() };
            unsafe { aether_mac_renderer_set_displays(self.ctx, ptr, raw.len() as u32) };
        }
        #[cfg(not(target_os = "macos"))]
        let _ = displays;
    }

    pub fn update_hud(&mut self, data: &HudData) {
        #[cfg(target_os = "macos")]
        unsafe { aether_mac_renderer_update_hud(self.ctx, data) };
        #[cfg(not(target_os = "macos"))]
        let _ = data;
    }

    pub fn set_mouse_sensitivity(&mut self, sens: f32) {
        #[cfg(target_os = "macos")]
        unsafe { aether_mac_renderer_set_mouse_sensitivity(self.ctx, sens) };
        #[cfg(not(target_os = "macos"))]
        let _ = sens;
    }

    pub fn set_mouse_lock(&mut self, locked: bool) {
        #[cfg(target_os = "macos")]
        unsafe { aether_mac_renderer_set_mouse_lock(self.ctx, locked) };
        #[cfg(not(target_os = "macos"))]
        let _ = locked;
    }

    pub fn set_keep_aspect(&mut self, keep: bool) {
        #[cfg(target_os = "macos")]
        unsafe { aether_mac_renderer_set_keep_aspect(self.ctx, keep) };
        #[cfg(not(target_os = "macos"))]
        let _ = keep;
    }

    pub fn resize_window(&mut self, width: u32, height: u32) {
        #[cfg(target_os = "macos")]
        unsafe { aether_mac_renderer_resize_window(self.ctx, width, height) };
        #[cfg(not(target_os = "macos"))]
        let _ = (width, height);
    }

    pub fn toggle_fullscreen(&mut self) {
        #[cfg(target_os = "macos")]
        unsafe { aether_mac_renderer_toggle_fullscreen(self.ctx) };
    }
}

impl Drop for NativeRenderer {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        if !self.ctx.is_null() {
            unsafe { aether_mac_renderer_destroy(self.ctx) };
            self.ctx = std::ptr::null_mut();
        }
    }
}
