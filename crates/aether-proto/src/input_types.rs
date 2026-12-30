use super::{ClientPermissions, StreamConfig};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ControllerKind {
    Xbox360,
    DualShock4,
    /// Phase 2 native Xbox Series X|S GIP controller
    XboxSeriesXS,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GamepadState {
    pub player_index: u8,
    pub kind: ControllerKind,
    pub buttons: u32,
    pub left_trigger: u16,
    pub right_trigger: u16,
    pub thumb_lx: i16,
    pub thumb_ly: i16,
    pub thumb_rx: i16,
    pub thumb_ry: i16,
    pub share_pressed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum InputEvent {
    MouseMoveRelative {
        dx: i32,
        dy: i32,
    },
    MouseMoveAbsolute {
        x_norm: u16,
        y_norm: u16,
    },
    MouseButton {
        button: u8,
        pressed: bool,
    },
    MouseWheel {
        delta_x: i16,
        delta_y: i16,
    },
    KeyScancode {
        scancode: u16,
        extended: bool,
        pressed: bool,
    },
    Gamepad(GamepadState),
    /// Windows Touch Injection (phase: 0=Down, 1=Move, 2=Up, 3=Cancel)
    Touch {
        pointer_id: u32,
        x_norm: u16,
        y_norm: u16,
        phase: u8,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ControlMessage {
    SessionNegotiate(StreamConfig),
    SessionAccepted {
        permissions: ClientPermissions,
        active_display_id: u32,
    },
    LaunchApp {
        app_id: String,
    },
    ClipboardText {
        text: String,
    },
    ClipboardImage {
        mime: String,
        png_bytes: Vec<u8>,
    },
    FileOffer {
        transfer_id: u64,
        filename: String,
        size_bytes: u64,
    },
    FileChunk {
        transfer_id: u64,
        offset: u64,
        data: Vec<u8>,
    },
    RequestKeyframe,
}
