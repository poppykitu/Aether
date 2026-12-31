use aether_proto::{ClientPermissions, ControlMessage, InputEvent};

/// Enforces Apollo-style per-client permissions before any input, mic, or control action reaches Windows.
pub struct PermissionGate {
    permissions: ClientPermissions,
}

impl PermissionGate {
    pub fn new(permissions: ClientPermissions) -> Self {
        Self { permissions }
    }

    pub fn allow_input(&self, event: &InputEvent) -> bool {
        match event {
            InputEvent::MouseMoveRelative { .. }
            | InputEvent::MouseMoveAbsolute { .. }
            | InputEvent::MouseButton { .. }
            | InputEvent::MouseWheel { .. }
            | InputEvent::Touch { .. } => self.permissions.contains(ClientPermissions::MOUSE_INPUT),
            InputEvent::KeyScancode { .. } => {
                self.permissions.contains(ClientPermissions::KEYBOARD_INPUT)
            }
            InputEvent::Gamepad(_) => self.permissions.contains(ClientPermissions::GAMEPAD_INPUT),
        }
    }

    pub fn allow_mic(&self) -> bool {
        self.permissions.contains(ClientPermissions::MIC_PASSTHRU)
    }

    pub fn allow_control(&self, msg: &ControlMessage) -> bool {
        match msg {
            ControlMessage::ClipboardText { .. } | ControlMessage::ClipboardImage { .. } => {
                self.permissions.contains(ClientPermissions::CLIPBOARD)
            }
            ControlMessage::FileOffer { .. } | ControlMessage::FileChunk { .. } => {
                self.permissions.contains(ClientPermissions::FILE_TRANSFER)
            }
            ControlMessage::LaunchApp { .. } => {
                self.permissions.contains(ClientPermissions::LAUNCH_APPS)
            }
            ControlMessage::SessionNegotiate(_)
            | ControlMessage::SessionAccepted { .. }
            | ControlMessage::RequestKeyframe
            | ControlMessage::ListDisplays
            | ControlMessage::DisplayList { .. } => true,
            ControlMessage::SwitchDisplay { .. }
            | ControlMessage::SetPrivacyBlank { .. }
            | ControlMessage::SetDisplayEnabled { .. } => {
                self.permissions.contains(ClientPermissions::VIEW_STREAM)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_only_blocks_input_and_clipboard() {
        let gate = PermissionGate::new(ClientPermissions::VIEW_STREAM);
        assert!(!gate.allow_input(&InputEvent::MouseMoveRelative { dx: 5, dy: -2 }));
        assert!(!gate.allow_input(&InputEvent::KeyScancode {
            scancode: 0x1E,
            extended: false,
            pressed: true,
        }));
        assert!(!gate.allow_mic());
        assert!(!gate.allow_control(&ControlMessage::ClipboardText {
            text: "secret".into()
        }));
        assert!(gate.allow_control(&ControlMessage::RequestKeyframe));
    }

    #[test]
    fn coop_friend_allows_gamepad_and_mic_only() {
        let gate = PermissionGate::new(
            ClientPermissions::VIEW_STREAM
                | ClientPermissions::GAMEPAD_INPUT
                | ClientPermissions::MIC_PASSTHRU,
        );
        assert!(!gate.allow_input(&InputEvent::MouseMoveRelative { dx: 1, dy: 1 }));
        assert!(gate.allow_mic());
        assert!(
            gate.allow_input(&InputEvent::Gamepad(aether_proto::GamepadState {
                player_index: 1,
                kind: aether_proto::ControllerKind::XboxSeriesXS,
                buttons: 0,
                left_trigger: 0,
                right_trigger: 0,
                thumb_lx: 0,
                thumb_ly: 0,
                thumb_rx: 0,
                thumb_ry: 0,
                share_pressed: true,
            }))
        );
    }
}
