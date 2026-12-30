use crate::{HostInputSink, VirtualDisplayDriver};
use aether_proto::{InputEvent, StreamConfig};
use aether_win_native::{
    aether_vdd_set_physical_monitors, AetherDisplaySpec, InputInjector, VirtualDisplay,
};
use anyhow::Result;
use std::sync::{Arc, Mutex};
use tracing::info;

/// Detaches the SudoVDA virtual display (even cross-process) so Windows reverts to the main monitor.
pub fn detach_virtual_display() {
    unsafe {
        aether_win_native::aether_vdd_detach(0);
    }
}

/// Windows implementation of `VirtualDisplayDriver` backed by SudoMaker VDD (`aether-win-native`).
pub struct WinVirtualDisplay {
    active: Mutex<Option<VirtualDisplay>>,
}

impl Default for WinVirtualDisplay {
    fn default() -> Self {
        Self::new()
    }
}

impl WinVirtualDisplay {
    pub fn new() -> Self {
        Self {
            active: Mutex::new(None),
        }
    }

    pub fn attach_spec(&self, spec: &AetherDisplaySpec, injector: &InputInjector) -> Option<u32> {
        let Ok(vdd) = VirtualDisplay::attach(spec) else {
            injector.reset_display_rect();
            return None;
        };
        let idx = vdd.dxgi_output_index().unwrap_or(0);
        if let Some((l, t, r, b)) = vdd.desktop_rect() {
            injector.set_display_rect(l, t, r, b);
            info!("Mouse absolute rect mapped to VDD: ({l},{t}) -> ({r},{b})");
        }
        info!(
            "SudoMaker VDD attached ({}x{}@{}Hz) -> DXGI output_index={idx}",
            spec.width, spec.height, spec.refresh_num
        );
        if let Ok(mut guard) = self.active.lock() {
            *guard = Some(vdd);
        }
        Some(idx)
    }

    pub fn ping(&self) {
        if let Ok(guard) = self.active.lock() {
            if let Some(ref vdd) = *guard {
                vdd.ping();
            }
        }
    }

    pub fn detach_active(&self) {
        if let Ok(mut guard) = self.active.lock() {
            *guard = None;
        }
    }
}

impl VirtualDisplayDriver for WinVirtualDisplay {
    fn attach_display(&self, config: &StreamConfig) -> Result<u32> {
        let spec = AetherDisplaySpec {
            width: config.width.clamp(640, 3840),
            height: config.height.clamp(480, 2160),
            refresh_num: config.refresh_num.clamp(30, 240),
            refresh_den: config.refresh_den.max(1),
            hdr: config.hdr,
        };
        let vdd = VirtualDisplay::attach(&spec)
            .map_err(|rc| anyhow::anyhow!("aether_vdd_attach failed (rc={rc})"))?;
        let id = vdd.display_id();
        if let Ok(mut guard) = self.active.lock() {
            *guard = Some(vdd);
        }
        Ok(id)
    }

    fn detach_display(&self, _display_id: u32) -> Result<()> {
        self.detach_active();
        Ok(())
    }

    fn set_physical_monitors_enabled(&self, enabled: bool) -> Result<()> {
        let rc = unsafe { aether_vdd_set_physical_monitors(enabled) };
        if rc == 0 {
            Ok(())
        } else {
            anyhow::bail!("aether_vdd_set_physical_monitors failed (rc={rc})")
        }
    }
}

type GamepadSlots = [Option<vigem_client::Xbox360Wired<Arc<vigem_client::Client>>>; 4];

/// Windows implementation of `HostInputSink` backed by `SendInput` and `ViGEmBus`.
pub struct WinInputSink {
    injector: Arc<InputInjector>,
    vigem: Option<Arc<vigem_client::Client>>,
    gamepads: Mutex<GamepadSlots>,
}

impl WinInputSink {
    pub fn new(injector: Arc<InputInjector>) -> Self {
        Self {
            injector,
            vigem: vigem_client::Client::connect().ok().map(Arc::new),
            gamepads: Mutex::new([None, None, None, None]),
        }
    }
}

impl HostInputSink for WinInputSink {
    fn inject_input(&self, event: InputEvent) -> Result<()> {
        match event {
            InputEvent::MouseMoveRelative { dx, dy } => self.injector.mouse_rel(dx, dy),
            InputEvent::MouseMoveAbsolute { x_norm, y_norm } => {
                self.injector.mouse_abs(x_norm, y_norm);
            }
            InputEvent::Touch {
                pointer_id,
                x_norm,
                y_norm,
                phase,
            } => self.injector.touch(pointer_id, x_norm, y_norm, phase),
            InputEvent::MouseButton { button, pressed } => {
                self.injector.mouse_button(button, pressed);
            }
            InputEvent::MouseWheel { delta_x, delta_y } => {
                self.injector.mouse_wheel(delta_x, delta_y);
            }
            InputEvent::KeyScancode {
                scancode,
                extended,
                pressed,
            } => self.injector.key_scancode(scancode, extended, pressed),
            InputEvent::Gamepad(gp) => {
                let idx = (gp.player_index as usize).min(3);
                if let Ok(mut slots) = self.gamepads.lock() {
                    if slots[idx].is_none() {
                        if let Some(ref vc) = self.vigem {
                            let mut target = vigem_client::Xbox360Wired::new(
                                Arc::clone(vc),
                                vigem_client::TargetId::XBOX360_WIRED,
                            );
                            if target.plugin().is_ok() && target.wait_ready().is_ok() {
                                info!("ViGEmBus Xbox 360 controller plugged in (player={idx})");
                                slots[idx] = Some(target);
                            }
                        }
                    }
                    if let Some(ref mut target) = slots[idx] {
                        let xg = vigem_client::XGamepad {
                            buttons: vigem_client::XButtons {
                                raw: gp.buttons as u16,
                            },
                            left_trigger: gp.left_trigger as u8,
                            right_trigger: gp.right_trigger as u8,
                            thumb_lx: gp.thumb_lx,
                            thumb_ly: gp.thumb_ly,
                            thumb_rx: gp.thumb_rx,
                            thumb_ry: gp.thumb_ry,
                        };
                        let _ = target.update(&xg);
                    }
                }
            }
        }
        Ok(())
    }
}
