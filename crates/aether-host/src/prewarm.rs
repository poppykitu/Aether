use crate::session::DxgiCaptureSource;
use crate::win_backend::WinVirtualDisplay;
use crate::VirtualDisplayDriver;
use aether_proto::{DecoderCapabilities, HostConfig};
use aether_win_native::{AetherDisplaySpec, InputInjector, TabletModeGuard};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;
use tracing::{info, warn};

/// Unclaimed pre-warmed VDD/DXGI pipeline TTL so failed punches never leave orphaned displays.
pub const PREWARM_TTL: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrewarmSpec {
    pub use_vdd: bool,
    pub width: u32,
    pub height: u32,
    pub refresh_num: u32,
    pub hdr: bool,
    pub privacy_blank_monitors: bool,
    pub auto_tablet_mode: bool,
    pub output_index: u32,
}

impl PrewarmSpec {
    pub fn from_caps(caps: &DecoderCapabilities, cfg: &HostConfig) -> Self {
        Self {
            use_vdd: caps.use_vdd,
            width: caps.max_width.clamp(640, 3840),
            height: caps.max_height.clamp(480, 2160),
            refresh_num: caps.max_fps.clamp(30, 240),
            hdr: caps.supports_hdr,
            privacy_blank_monitors: caps
                .privacy_blank_monitors
                .unwrap_or(cfg.stream_settings.privacy_blank_monitors),
            auto_tablet_mode: cfg.stream_settings.auto_tablet_mode,
            output_index: cfg.stream_settings.output_index,
        }
    }

    pub fn display_spec(&self) -> AetherDisplaySpec {
        AetherDisplaySpec {
            width: self.width,
            height: self.height,
            refresh_num: self.refresh_num,
            refresh_den: 1,
            hdr: self.hdr,
        }
    }
}

pub struct PrewarmedPipeline {
    pub spec: PrewarmSpec,
    pub vdd: WinVirtualDisplay,
    pub output_idx: u32,
    pub vdd_attached: bool,
    pub monitors_blanked: bool,
    pub tablet_mode_guard: Option<TabletModeGuard>,
    pub capture: DxgiCaptureSource,
    pub started_at: Instant,
}

impl PrewarmedPipeline {
    pub fn teardown(self) {
        let Self {
            vdd,
            monitors_blanked,
            tablet_mode_guard,
            capture,
            ..
        } = self;
        drop(capture);
        if monitors_blanked {
            let _ = vdd.set_physical_monitors_enabled(true);
            info!("Prewarm teardown: physical monitors restored");
        }
        drop(tablet_mode_guard);
        drop(vdd);
    }
}

enum PrewarmEntry {
    Building {
        session_id: u32,
        spec: PrewarmSpec,
        generation: u64,
        ready_rx: oneshot::Receiver<Option<PrewarmedPipeline>>,
    },
    Ready {
        session_id: u32,
        generation: u64,
        pipeline: PrewarmedPipeline,
    },
}

struct PrewarmState {
    entry: Option<PrewarmEntry>,
    next_gen: u64,
    last_spec: Option<PrewarmSpec>,
    per_device: HashMap<String, PrewarmSpec>,
}

/// Coordinates pre-warming SudoVDA VDD, privacy blanking, Tablet Mode, and DXGI capture
/// on `IncomingConnect` — overlapping the ~6s Windows display reconfiguration with UDP punching
/// and `Noise_XX` handshake.
#[derive(Clone)]
pub struct PrewarmCoordinator {
    state: Arc<Mutex<PrewarmState>>,
}

impl Default for PrewarmCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl PrewarmCoordinator {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(PrewarmState {
                entry: None,
                next_gen: 1,
                last_spec: None,
                per_device: HashMap::new(),
            })),
        }
    }

    pub fn remember_client_spec(&self, device_id: &str, spec: PrewarmSpec) {
        if let Ok(mut g) = self.state.lock() {
            g.last_spec = Some(spec);
            if !device_id.trim().is_empty() {
                g.per_device.insert(device_id.to_string(), spec);
            }
        }
    }

    pub fn lookup_spec_for_device(&self, device_id: &str, cfg: &HostConfig) -> Option<PrewarmSpec> {
        let g = self.state.lock().ok()?;
        let base = g.per_device.get(device_id).copied().or(g.last_spec)?;
        // Apply current host settings in case privacy/tablet/output changed since last connect.
        Some(PrewarmSpec {
            privacy_blank_monitors: cfg.stream_settings.privacy_blank_monitors,
            auto_tablet_mode: cfg.stream_settings.auto_tablet_mode,
            output_index: cfg.stream_settings.output_index,
            ..base
        })
    }

    /// Triggers background pre-warming for `from_device_id` right when `IncomingConnect` arrives.
    /// Reuses an existing matching build/ready pipeline on retry (updating `session_id` + TTL).
    pub fn trigger(
        &self,
        session_id: u32,
        from_device_id: &str,
        cfg: &HostConfig,
        injector: Arc<InputInjector>,
    ) {
        let Some(spec) = self.lookup_spec_for_device(from_device_id, cfg) else {
            info!(
                "Host prewarm skipped for unknown device={from_device_id} (will learn spec on first session)"
            );
            return;
        };

        let (my_gen, stale_to_drop) = {
            let Ok(mut g) = self.state.lock() else {
                return;
            };
            let state = &mut *g;
            match state.entry.as_mut() {
                Some(PrewarmEntry::Ready {
                    session_id: sid,
                    generation,
                    pipeline,
                }) if pipeline.spec == spec => {
                    state.next_gen = state.next_gen.wrapping_add(1);
                    let ng = state.next_gen;
                    *sid = session_id;
                    *generation = ng;
                    info!(
                        "[PERF] Host prewarm already READY — reusing for session={session_id} ({}x{}@{}Hz)",
                        spec.width, spec.height, spec.refresh_num
                    );
                    self.spawn_watchdog(ng);
                    return;
                }
                Some(PrewarmEntry::Building {
                    session_id: sid,
                    spec: existing_spec,
                    generation,
                    ..
                }) if *existing_spec == spec => {
                    state.next_gen = state.next_gen.wrapping_add(1);
                    let ng = state.next_gen;
                    *sid = session_id;
                    *generation = ng;
                    info!("[PERF] Host prewarm already BUILDING — binding to session={session_id}");
                    self.spawn_watchdog(ng);
                    return;
                }
                _ => {
                    let stale = state.entry.take();
                    state.next_gen = state.next_gen.wrapping_add(1);
                    let ng = state.next_gen;
                    (ng, stale)
                }
            }
        };

        let (ready_tx, ready_rx) = oneshot::channel();
        {
            if let Ok(mut g) = self.state.lock() {
                g.entry = Some(PrewarmEntry::Building {
                    session_id,
                    spec,
                    generation: my_gen,
                    ready_rx,
                });
            }
        }

        let state_ref = Arc::clone(&self.state);
        tokio::task::spawn_blocking(move || {
            if let Some(PrewarmEntry::Ready { pipeline, .. }) = stale_to_drop {
                pipeline.teardown();
            }
            let started = Instant::now();
            info!(
                "[PERF] Host prewarm START session={session_id} use_vdd={} {}x{}@{}Hz privacy={}",
                spec.use_vdd,
                spec.width,
                spec.height,
                spec.refresh_num,
                spec.privacy_blank_monitors
            );
            let built = build_pipeline_blocking(spec, &injector, started);
            let Some(pipeline) = built else {
                if let Ok(mut g) = state_ref.lock() {
                    if matches!(g.entry, Some(PrewarmEntry::Building { generation, .. }) if generation == my_gen)
                    {
                        g.entry = None;
                    }
                }
                let _ = ready_tx.send(None);
                return;
            };
            info!(
                "[PERF] Host prewarm READY in {}ms (vdd_attached={}, output_idx={})",
                started.elapsed().as_millis(),
                pipeline.vdd_attached,
                pipeline.output_idx
            );

            // If someone is awaiting `ready_rx` via `take_for_session`, hand it straight over.
            // Otherwise park it in `PrewarmEntry::Ready` for zero-wait reuse once handshake completes.
            let mut handed_off = false;
            let current_sid = {
                let Ok(g) = state_ref.lock() else {
                    pipeline.teardown();
                    return;
                };
                match g.entry.as_ref() {
                    Some(PrewarmEntry::Building {
                        session_id: sid,
                        generation,
                        ..
                    }) if *generation == my_gen => Some(*sid),
                    _ => None,
                }
            };
            if current_sid.is_none() {
                // Either `take_for_session` took the receiver OR watchdog cancelled us.
                if let Err(Some(unused)) = ready_tx.send(Some(pipeline)) {
                    unused.teardown();
                } else {
                    handed_off = true;
                }
            } else if let Some(sid) = current_sid {
                if let Ok(mut g) = state_ref.lock() {
                    if matches!(g.entry, Some(PrewarmEntry::Building { generation, .. }) if generation == my_gen)
                    {
                        g.entry = Some(PrewarmEntry::Ready {
                            session_id: sid,
                            generation: my_gen,
                            pipeline,
                        });
                        handed_off = true;
                    }
                }
            }
            if !handed_off {
                warn!("Host prewarm completed after cancellation; torn down cleanly");
            }
        });

        self.spawn_watchdog(my_gen);
    }

    fn spawn_watchdog(&self, expected_gen: u64) {
        let state_ref = Arc::clone(&self.state);
        tokio::spawn(async move {
            tokio::time::sleep(PREWARM_TTL).await;
            let stale = {
                let Ok(mut g) = state_ref.lock() else {
                    return;
                };
                match g.entry.as_ref() {
                    Some(PrewarmEntry::Ready { generation, .. })
                    | Some(PrewarmEntry::Building { generation, .. })
                        if *generation == expected_gen =>
                    {
                        g.entry.take()
                    }
                    _ => None,
                }
            };
            if let Some(PrewarmEntry::Ready { pipeline, .. }) = stale {
                info!(
                    "Host prewarm expired after {:?}; tearing down VDD/monitors",
                    PREWARM_TTL
                );
                let _ = tokio::task::spawn_blocking(move || pipeline.teardown()).await;
            } else if stale.is_some() {
                info!("Host prewarm build cancelled after {:?}", PREWARM_TTL);
            }
        });
    }

    /// Claims a pre-warmed pipeline for `session_id` if its spec matches `target_spec`.
    /// If the background build is still in flight, awaits it instead of attaching VDD twice.
    pub async fn take_for_session(
        &self,
        session_id: u32,
        target_spec: PrewarmSpec,
    ) -> Option<PrewarmedPipeline> {
        let taken = {
            let Ok(mut g) = self.state.lock() else {
                return None;
            };
            match g.entry.as_ref() {
                Some(PrewarmEntry::Ready {
                    session_id: sid, ..
                }) if *sid == session_id => g.entry.take(),
                Some(PrewarmEntry::Building {
                    session_id: sid, ..
                }) if *sid == session_id => g.entry.take(),
                Some(PrewarmEntry::Ready { pipeline, .. }) if pipeline.spec == target_spec => {
                    g.entry.take()
                }
                _ => None,
            }
        };

        let pipeline = match taken {
            Some(PrewarmEntry::Ready { pipeline, .. }) => Some(pipeline),
            Some(PrewarmEntry::Building { ready_rx, .. }) => {
                info!("[PERF] Host session={session_id} waiting on in-flight prewarm...");
                ready_rx.await.ok().flatten()
            }
            None => None,
        }?;

        if pipeline.spec == target_spec {
            info!(
                "[PERF] Host session={session_id} claimed WARM pipeline (age={}ms)",
                pipeline.started_at.elapsed().as_millis()
            );
            Some(pipeline)
        } else {
            info!(
                "Host prewarm spec mismatch for session={session_id}; tearing down and rebuilding exact spec"
            );
            let _ = tokio::task::spawn_blocking(move || pipeline.teardown()).await;
            None
        }
    }

    /// Releases any unclaimed pre-warmed pipeline during host shutdown.
    pub fn shutdown(&self) {
        let stale = self.state.lock().ok().and_then(|mut g| g.entry.take());
        if let Some(PrewarmEntry::Ready { pipeline, .. }) = stale {
            pipeline.teardown();
        }
    }
}

fn build_pipeline_blocking(
    spec: PrewarmSpec,
    injector: &InputInjector,
    started: Instant,
) -> Option<PrewarmedPipeline> {
    let vdd = WinVirtualDisplay::new();
    let (output_idx, vdd_attached) = if spec.use_vdd {
        let vdd_spec = spec.display_spec();
        match vdd.attach_spec(&vdd_spec, injector) {
            Some(idx) => (idx, true),
            None => (spec.output_index, false),
        }
    } else {
        injector.reset_display_rect();
        (spec.output_index, false)
    };

    let mut monitors_blanked = false;
    if vdd_attached && spec.privacy_blank_monitors {
        match vdd.set_physical_monitors_enabled(false) {
            Ok(()) => {
                monitors_blanked = true;
                info!(
                    "Privacy mode enabled (prewarm): physical monitors blanked while VDD is active"
                );
            }
            Err(e) => {
                warn!("Privacy mode failed to blank physical monitors during prewarm: {e}");
            }
        }
    }

    let tablet_mode_guard = if spec.auto_tablet_mode {
        let guard = TabletModeGuard::acquire();
        if guard.is_active() {
            info!("Auto Tablet Mode enabled (prewarm)");
        }
        Some(guard)
    } else {
        None
    };

    let Some(capture) = DxgiCaptureSource::new(output_idx) else {
        if monitors_blanked {
            let _ = vdd.set_physical_monitors_enabled(true);
        }
        drop(tablet_mode_guard);
        drop(vdd);
        warn!("DXGI Desktop Duplication unavailable during prewarm (output_idx={output_idx})");
        return None;
    };

    if !vdd_attached {
        if let Some((l, t, r, b)) = capture.desktop_rect() {
            injector.set_display_rect(l, t, r, b);
        }
    }

    Some(PrewarmedPipeline {
        spec,
        vdd,
        output_idx,
        vdd_attached,
        monitors_blanked,
        tablet_mode_guard,
        capture,
        started_at: started,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_and_updates_device_spec_with_current_host_settings() {
        let coord = PrewarmCoordinator::new();
        let mut cfg = HostConfig::default();
        assert!(coord.lookup_spec_for_device("phone-1", &cfg).is_none());

        let spec = PrewarmSpec {
            use_vdd: true,
            width: 2100,
            height: 944,
            refresh_num: 120,
            hdr: false,
            privacy_blank_monitors: true,
            auto_tablet_mode: true,
            output_index: 0,
        };
        coord.remember_client_spec("phone-1", spec);

        cfg.stream_settings.privacy_blank_monitors = false;
        cfg.stream_settings.auto_tablet_mode = false;
        cfg.stream_settings.output_index = 2;

        let looked = coord.lookup_spec_for_device("phone-1", &cfg).unwrap();
        assert_eq!(looked.width, 2100);
        assert_eq!(looked.height, 944);
        assert_eq!(looked.refresh_num, 120);
        assert!(!looked.privacy_blank_monitors);
        assert!(!looked.auto_tablet_mode);
        assert_eq!(looked.output_index, 2);

        // Unknown device falls back to global last_spec.
        let fallback = coord.lookup_spec_for_device("phone-2", &cfg).unwrap();
        assert_eq!(fallback.width, 2100);
    }

    #[test]
    fn prewarm_spec_clamps_caps_bounds() {
        let caps = DecoderCapabilities {
            hw_codecs: vec![],
            supports_10bit: false,
            supports_hdr: true,
            supports_444: false,
            max_width: 9999,
            max_height: 100,
            max_fps: 999,
            use_vdd: true,
            max_bitrate_kbps: None,
            encode_scale_pct: None,
            privacy_blank_monitors: None,
            target_display_index: None,
        };
        let spec = PrewarmSpec::from_caps(&caps, &HostConfig::default());
        assert_eq!(spec.width, 3840);
        assert_eq!(spec.height, 480);
        assert_eq!(spec.refresh_num, 240);
        assert!(spec.hdr);
    }
}
