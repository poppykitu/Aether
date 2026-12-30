#[cfg(target_os = "macos")]
use aether_mac_native::{AetherClientInputEvent, AudioPlayer};
#[cfg(target_os = "windows")]
use aether_win_native::{AetherClientInputEvent, AudioPlayer};
use aether_proto::{ControllerKind, GamepadState, InputEvent, OpusAudioDecoder};

pub(crate) fn map_native_input(ev: AetherClientInputEvent) -> Option<InputEvent> {
    match ev.kind {
        1 => Some(InputEvent::MouseMoveAbsolute {
            x_norm: ev.x.clamp(0, 65535) as u16,
            y_norm: ev.y.clamp(0, 65535) as u16,
        }),
        2 => Some(InputEvent::MouseMoveRelative { dx: ev.x, dy: ev.y }),
        3 => Some(InputEvent::MouseButton {
            button: ev.button,
            pressed: ev.pressed,
        }),
        4 => Some(InputEvent::MouseWheel {
            delta_x: 0,
            delta_y: ev.y as i16,
        }),
        5 => Some(InputEvent::KeyScancode {
            scancode: ev.scancode,
            extended: ev.extended,
            pressed: ev.pressed,
        }),
        6 => Some(InputEvent::Gamepad(GamepadState {
            player_index: 0,
            kind: ControllerKind::Xbox360,
            buttons: ev.gp_buttons,
            left_trigger: ev.gp_lt,
            right_trigger: ev.gp_rt,
            thumb_lx: ev.gp_lx,
            thumb_ly: ev.gp_ly,
            thumb_rx: ev.gp_rx,
            thumb_ry: ev.gp_ry,
            share_pressed: false,
        })),
        _ => None,
    }
}

pub(crate) fn handle_audio_frame(
    sequence: u32,
    pt: &[u8],
    last_audio_seq: &mut u32,
    audio_player: &mut Option<AudioPlayer>,
    opus_dec: &mut Option<OpusAudioDecoder>,
    opus_pcm: &mut [i16],
) {
    if sequence <= *last_audio_seq {
        return;
    }
    let lost = *last_audio_seq > 0 && sequence > *last_audio_seq + 1;
    *last_audio_seq = sequence;
    if pt.len() <= 4 {
        return;
    }
    let sample_rate = u32::from_le_bytes([pt[0], pt[1], pt[2], pt[3]]);
    if audio_player.is_none() {
        *audio_player = AudioPlayer::new(sample_rate, 2);
    }
    if let (Some(ref mut player), Some(ref mut dec)) = (audio_player, opus_dec) {
        if lost {
            if let Ok(plc_frames) = dec.decode(&[], opus_pcm, true) {
                player.write_i16(&opus_pcm[..plc_frames * 2]);
            }
        }
        if let Ok(frames) = dec.decode(&pt[4..], opus_pcm, false) {
            player.write_i16(&opus_pcm[..frames * 2]);
        }
    }
}
