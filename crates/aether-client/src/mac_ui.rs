use crate::media::map_native_input;
use aether_mac_native::{
    client_screen_size, AetherCodec, HudData, MacDisplayInfo, MenuAction, MenuState, NativeRenderer,
};
use aether_proto::InputEvent;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use std::time::Duration;

pub(crate) enum UiCommand {
    Open {
        title: String,
        codec: AetherCodec,
        input_tx: tokio::sync::mpsc::UnboundedSender<InputEvent>,
        menu_tx: tokio::sync::mpsc::UnboundedSender<MenuAction>,
        closed_flag: Arc<AtomicBool>,
        ready_tx: mpsc::SyncSender<bool>,
    },
    SetTitle(String),
    SetCodec(AetherCodec),
    SetMenuState(MenuState),
    SetDisplays(Vec<MacDisplayInfo>),
    UpdateHud(HudData),
    SetMouseSens(f32),
    SetMouseLock(bool),
    SetKeepAspect(bool),
    ResizePreset(i32),
    ToggleFullscreen,
    Present(Vec<u8>),
    Close,
}

struct UiState {
    renderer: Option<NativeRenderer>,
    input_tx: Option<tokio::sync::mpsc::UnboundedSender<InputEvent>>,
    menu_tx: Option<tokio::sync::mpsc::UnboundedSender<MenuAction>>,
    closed_flag: Option<Arc<AtomicBool>>,
}

pub(crate) fn run_main_ui_loop(ui_rx: mpsc::Receiver<UiCommand>, stop_flag: &AtomicBool) {
    let mut state = UiState {
        renderer: None,
        input_tx: None,
        menu_tx: None,
        closed_flag: None,
    };

    loop {
        let cmd = if state.renderer.is_some() {
            ui_rx.recv_timeout(Duration::from_millis(4)).ok()
        } else {
            match ui_rx.recv_timeout(Duration::from_millis(50)) {
                Ok(c) => Some(c),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        };

        if let Some(c) = cmd {
            if !handle_ui_cmd(c, &mut state) {
                break;
            }
        }
        while let Ok(c) = ui_rx.try_recv() {
            if !handle_ui_cmd(c, &mut state) {
                return;
            }
        }

        if let Some(ref mut r) = state.renderer {
            if !r.pump_events() || stop_flag.load(Ordering::Relaxed) {
                if let Some(ref f) = state.closed_flag {
                    f.store(true, Ordering::SeqCst);
                }
                state.renderer = None;
                state.input_tx = None;
                state.menu_tx = None;
                state.closed_flag = None;
                continue;
            }
            if let Some(ref tx) = state.input_tx {
                while let Some(ev) = r.pop_input() {
                    if let Some(pev) = map_native_input(ev) {
                        let _ = tx.send(pev);
                    }
                }
            }
            if let Some(ref tx) = state.menu_tx {
                while let Some(action) = r.pop_menu_action() {
                    let _ = tx.send(action);
                }
            }
        } else if stop_flag.load(Ordering::Relaxed) {
            break;
        }
    }
}

fn handle_ui_cmd(cmd: UiCommand, state: &mut UiState) -> bool {
    match cmd {
        UiCommand::Open {
            title,
            codec,
            input_tx,
            menu_tx,
            closed_flag,
            ready_tx,
        } => {
            if let Some(ref mut r) = state.renderer {
                r.set_title(&title);
                r.set_codec(codec);
                state.input_tx = Some(input_tx);
                state.menu_tx = Some(menu_tx);
                state.closed_flag = Some(closed_flag);
                let _ = ready_tx.send(true);
                return true;
            }
            state.renderer = NativeRenderer::new(&title, 1280, 720, codec);
            let ok = state.renderer.is_some();
            if ok {
                state.input_tx = Some(input_tx);
                state.menu_tx = Some(menu_tx);
                state.closed_flag = Some(closed_flag);
            }
            let _ = ready_tx.send(ok);
            true
        }
        UiCommand::SetTitle(title) => {
            if let Some(ref mut r) = state.renderer {
                r.set_title(&title);
            }
            true
        }
        UiCommand::SetCodec(codec) => {
            if let Some(ref mut r) = state.renderer {
                r.set_codec(codec);
            }
            true
        }
        UiCommand::SetMenuState(menu_state) => {
            if let Some(ref mut r) = state.renderer {
                r.set_menu_state(&menu_state);
            }
            true
        }
        UiCommand::SetDisplays(displays) => {
            if let Some(ref mut r) = state.renderer {
                r.set_displays(&displays);
            }
            true
        }
        UiCommand::UpdateHud(hud) => {
            if let Some(ref mut r) = state.renderer {
                r.update_hud(&hud);
            }
            true
        }
        UiCommand::SetMouseSens(sens) => {
            if let Some(ref mut r) = state.renderer {
                r.set_mouse_sensitivity(sens);
            }
            true
        }
        UiCommand::SetMouseLock(locked) => {
            if let Some(ref mut r) = state.renderer {
                r.set_mouse_lock(locked);
            }
            true
        }
        UiCommand::SetKeepAspect(keep) => {
            if let Some(ref mut r) = state.renderer {
                r.set_keep_aspect(keep);
            }
            true
        }
        UiCommand::ResizePreset(preset) => {
            if let Some(ref mut r) = state.renderer {
                let (w, h) = match preset {
                    1 => (1280, 720),
                    2 => (1920, 1080),
                    _ => {
                        let (sw, sh) = client_screen_size();
                        ((sw * 9 / 10).max(800), (sh * 9 / 10).max(600))
                    }
                };
                r.resize_window(w, h);
            }
            true
        }
        UiCommand::ToggleFullscreen => {
            if let Some(ref mut r) = state.renderer {
                r.toggle_fullscreen();
            }
            true
        }
        UiCommand::Present(frame) => {
            if let Some(ref mut r) = state.renderer {
                r.present_frame(&frame);
            }
            true
        }
        UiCommand::Close => {
            state.renderer = None;
            state.input_tx = None;
            state.menu_tx = None;
            state.closed_flag = None;
            false
        }
    }
}
