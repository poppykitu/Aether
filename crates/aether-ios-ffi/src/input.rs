use crate::session::{DISPLAY_SWITCH_TX, FORCE_IDR_REQ, INPUT_TX, MIC_TX, SESSION_ACTIVE};
use aether_proto::{ControllerKind, GamepadState, InputEvent};
use std::sync::atomic::Ordering;

fn send_input_event(ev: InputEvent) {
    if let Ok(guard) = INPUT_TX.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(ev);
        }
    }
}

#[no_mangle]
pub extern "C" fn aether_ios_send_mouse_rel(dx: i32, dy: i32) {
    send_input_event(InputEvent::MouseMoveRelative { dx, dy });
}

#[no_mangle]
pub extern "C" fn aether_ios_send_mouse_abs(x_norm: f32, y_norm: f32) {
    send_input_event(InputEvent::MouseMoveAbsolute {
        x_norm: (x_norm.clamp(0.0, 1.0) * 65535.0).round() as u16,
        y_norm: (y_norm.clamp(0.0, 1.0) * 65535.0).round() as u16,
    });
}

#[no_mangle]
pub extern "C" fn aether_ios_send_mouse_btn(button: i32, pressed: bool) {
    send_input_event(InputEvent::MouseButton {
        button: button.clamp(0, 255) as u8,
        pressed,
    });
}

#[no_mangle]
pub extern "C" fn aether_ios_send_mouse_wheel(delta_x: i32, delta_y: i32) {
    send_input_event(InputEvent::MouseWheel {
        delta_x: delta_x.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
        delta_y: delta_y.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
    });
}

#[no_mangle]
pub extern "C" fn aether_ios_send_touch(pointer_id: i32, x_norm: f32, y_norm: f32, phase: i32) {
    send_input_event(InputEvent::Touch {
        pointer_id: pointer_id.max(0) as u32,
        x_norm: (x_norm.clamp(0.0, 1.0) * 65535.0).round() as u16,
        y_norm: (y_norm.clamp(0.0, 1.0) * 65535.0).round() as u16,
        phase: phase.clamp(0, 3) as u8,
    });
}

#[no_mangle]
pub extern "C" fn aether_ios_send_key_scancode(scancode: u16, extended: bool, pressed: bool) {
    send_input_event(InputEvent::KeyScancode {
        scancode,
        extended,
        pressed,
    });
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn aether_ios_send_gamepad(
    buttons: i32,
    lt: i32,
    rt: i32,
    lx: i32,
    ly: i32,
    rx: i32,
    ry: i32,
) {
    send_input_event(InputEvent::Gamepad(GamepadState {
        player_index: 0,
        kind: ControllerKind::Xbox360,
        buttons: buttons as u32,
        left_trigger: lt.clamp(0, 255) as u16,
        right_trigger: rt.clamp(0, 255) as u16,
        thumb_lx: lx.clamp(-32768, 32767) as i16,
        thumb_ly: ly.clamp(-32768, 32767) as i16,
        thumb_rx: rx.clamp(-32768, 32767) as i16,
        thumb_ry: ry.clamp(-32768, 32767) as i16,
        share_pressed: false,
    }));
}

#[no_mangle]
pub unsafe extern "C" fn aether_ios_send_mic_pcm(
    pcm_bytes: *const u8,
    len: usize,
    sample_rate: i32,
    channels: i32,
) {
    if pcm_bytes.is_null() || len == 0 {
        return;
    }
    let slice = unsafe { std::slice::from_raw_parts(pcm_bytes, len) };
    let sr = sample_rate.clamp(8_000, 48_000) as u16;
    let ch = channels.clamp(1, 2) as u8;
    let mut payload = Vec::with_capacity(6 + slice.len());
    payload.extend_from_slice(b"P1");
    payload.extend_from_slice(&sr.to_le_bytes());
    payload.push(ch);
    payload.push(0);
    payload.extend_from_slice(slice);
    if let Ok(guard) = MIC_TX.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(payload);
        }
    }
}

#[no_mangle]
pub extern "C" fn aether_ios_switch_display(target_display: i32) {
    if let Ok(guard) = DISPLAY_SWITCH_TX.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(target_display);
        }
    }
}

#[no_mangle]
pub extern "C" fn aether_ios_request_idr() {
    FORCE_IDR_REQ.store(true, Ordering::SeqCst);
}

#[no_mangle]
pub extern "C" fn aether_ios_stop_session() {
    SESSION_ACTIVE.store(false, Ordering::SeqCst);
}
