use aether_proto::{FeedbackPacket, InputEvent};

/// Builds a forced-IDR feedback packet (`loss_rate_ppm >= 1_000` triggers host RFI keyframe).
pub(crate) fn idr_request_feedback(last_frame_id: u32, rtt_us: u32, jitter_us: u32) -> FeedbackPacket {
    FeedbackPacket {
        rtt_us,
        jitter_us,
        loss_rate_ppm: 10_000,
        last_good_frame_id: last_frame_id,
    }
}

/// Produces PS/2 Set-1 press + reverse-release events for common Windows shortcuts.
pub(crate) fn windows_key_combo(combo_id: i32) -> Vec<InputEvent> {
    let keys: &[(u16, bool)] = match combo_id {
        1 => &[(0x1D, false), (0x38, false), (0x53, true)], // Ctrl+Alt+Del
        2 => &[(0x38, false), (0x0F, false)],                 // Alt+Tab
        3 => &[(0x5B, true), (0x20, false)],                  // Win+D
        4 => &[(0x5B, true), (0x26, false)],                  // Win+L
        5 => &[(0x5B, true), (0x2A, false), (0x1F, false)],  // Win+Shift+S
        6 => &[(0x37, true)],                                 // PrintScreen
        _ => return Vec::new(),
    };
    let mut events = Vec::with_capacity(keys.len() * 2);
    for &(scancode, extended) in keys {
        events.push(InputEvent::KeyScancode {
            scancode,
            extended,
            pressed: true,
        });
    }
    for &(scancode, extended) in keys.iter().rev() {
        events.push(InputEvent::KeyScancode {
            scancode,
            extended,
            pressed: false,
        });
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_combos_are_balanced_press_and_release() {
        for id in 1..=6 {
            let evs = windows_key_combo(id);
            assert!(!evs.is_empty() && evs.len() % 2 == 0);
            let half = evs.len() / 2;
            assert!(evs[..half]
                .iter()
                .all(|e| matches!(e, InputEvent::KeyScancode { pressed: true, .. })));
            assert!(evs[half..]
                .iter()
                .all(|e| matches!(e, InputEvent::KeyScancode { pressed: false, .. })));
        }
        assert!(windows_key_combo(99).is_empty());
    }
}
