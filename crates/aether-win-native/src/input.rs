use crate::ffi::*;

/// Restores Windows Tablet Mode / ConvertibleSlateMode registry keys if an orphaned
/// crash-recovery journal is present on disk from a prior terminated host process.
pub fn recover_orphaned_tablet_mode() {
    unsafe { aether_tablet_mode_recover_if_orphaned() };
}

/// RAII guard that forces Windows Tablet/Touch registry settings while a session is active.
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
