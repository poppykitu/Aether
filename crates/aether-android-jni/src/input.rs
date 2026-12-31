use crate::jstr;
use crate::session::{CONTROL_TX, FORCE_IDR_REQ, INPUT_TX, MIC_TX, SESSION_ACTIVE};
use aether_proto::ControlMessage;
use aether_proto::{ControllerKind, GamepadState, InputEvent};
use jni::objects::{JByteArray, JClass, JString};
use jni::sys::{jboolean, jfloat, jint};
use jni::JNIEnv;
use std::sync::atomic::Ordering;

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeSendMouseRel<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    dx: jint,
    dy: jint,
) {
    if let Ok(guard) = INPUT_TX.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(InputEvent::MouseMoveRelative { dx, dy });
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeSendMouseAbs<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    x_norm: jfloat,
    y_norm: jfloat,
) {
    if let Ok(guard) = INPUT_TX.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(InputEvent::MouseMoveAbsolute {
                x_norm: (x_norm.clamp(0.0, 1.0) * 65535.0).round() as u16,
                y_norm: (y_norm.clamp(0.0, 1.0) * 65535.0).round() as u16,
            });
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeSendTouch<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    pointer_id: jint,
    x_norm: jfloat,
    y_norm: jfloat,
    phase: jint,
) {
    if let Ok(guard) = INPUT_TX.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(InputEvent::Touch {
                pointer_id: pointer_id.max(0) as u32,
                x_norm: (x_norm.clamp(0.0, 1.0) * 65535.0).round() as u16,
                y_norm: (y_norm.clamp(0.0, 1.0) * 65535.0).round() as u16,
                phase: phase.clamp(0, 3) as u8,
            });
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeSendMouseBtn<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    button: jint,
    pressed: jboolean,
) {
    if let Ok(guard) = INPUT_TX.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(InputEvent::MouseButton {
                button: button as u8,
                pressed: pressed != 0,
            });
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeSendMicPcm<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    pcm: JByteArray<'local>,
    sample_rate: jint,
    channels: jint,
) {
    if let Ok(bytes) = env.convert_byte_array(pcm) {
        if bytes.is_empty() {
            return;
        }
        let sr = sample_rate.clamp(8_000, 48_000) as u16;
        let ch = channels.clamp(1, 2) as u8;
        let mut payload = Vec::with_capacity(6 + bytes.len());
        payload.extend_from_slice(b"P1");
        payload.extend_from_slice(&sr.to_le_bytes());
        payload.push(ch);
        payload.push(0);
        payload.extend_from_slice(&bytes);
        if let Ok(guard) = MIC_TX.lock() {
            if let Some(ref tx) = *guard {
                let _ = tx.send(payload);
            }
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeSendMouseWheel<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    delta_x: jint,
    delta_y: jint,
) {
    if let Ok(guard) = INPUT_TX.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(InputEvent::MouseWheel {
                delta_x: delta_x.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
                delta_y: delta_y.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
            });
        }
    }
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeSendGamepad<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    buttons: jint,
    lt: jint,
    rt: jint,
    lx: jint,
    ly: jint,
    rx: jint,
    ry: jint,
) {
    if let Ok(guard) = INPUT_TX.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(InputEvent::Gamepad(GamepadState {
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
    }
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeRequestIdr<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) {
    FORCE_IDR_REQ.store(true, Ordering::SeqCst);
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeSwitchDisplay<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    output_index: jint,
) {
    if output_index < 0 {
        return;
    }
    if let Ok(guard) = CONTROL_TX.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(ControlMessage::SwitchDisplay {
                output_index: output_index as u32,
            });
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeSetPrivacyBlank<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    enabled: jboolean,
) {
    if let Ok(guard) = CONTROL_TX.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(ControlMessage::SetPrivacyBlank {
                enabled: enabled != 0,
            });
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeSetDisplayEnabled<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    id: JString<'local>,
    is_virtual: jboolean,
    enabled: jboolean,
) {
    let display_id = jstr(&mut env, &id);
    if let Ok(guard) = CONTROL_TX.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(ControlMessage::SetDisplayEnabled {
                id: display_id,
                is_virtual: is_virtual != 0,
                enabled: enabled != 0,
            });
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeRefreshDisplays<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) {
    if let Ok(guard) = CONTROL_TX.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(ControlMessage::ListDisplays);
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_app_aether_stream_AetherNative_nativeStopSession<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) {
    SESSION_ACTIVE.store(false, Ordering::SeqCst);
}
