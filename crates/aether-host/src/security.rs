use aether_proto::{ClientPermissions, HostEvent};
use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

const MAX_PIN_FAILURES: u32 = 3;
const PIN_LOCKOUT_SECS: u64 = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinVerifyResult {
    Allowed,
    Disabled,
    WrongPin { remaining_attempts: u32 },
    LockedOut { retry_after_secs: u64 },
}

/// Guards direct unauthenticated LAN connections with a 6-digit PIN and per-IP lockout.
pub struct LanPinGate {
    enabled: bool,
    pin: String,
    failures: HashMap<IpAddr, (u32, Option<Instant>)>,
}

impl LanPinGate {
    pub fn new(enabled: bool, pin: String) -> Self {
        Self {
            enabled,
            pin,
            failures: HashMap::new(),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn pin(&self) -> &str {
        &self.pin
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn set_pin(&mut self, pin: String) {
        if pin.len() == 6 && pin.chars().all(|c| c.is_ascii_digit()) {
            self.pin = pin;
        }
    }

    pub fn verify(
        &mut self,
        peer_ip: IpAddr,
        provided_pin: Option<&str>,
        now: Instant,
    ) -> PinVerifyResult {
        if !self.enabled {
            return PinVerifyResult::Disabled;
        }
        if let Some((_, Some(until))) = self.failures.get(&peer_ip) {
            if now < *until {
                let rem = until.saturating_duration_since(now).as_secs().max(1);
                return PinVerifyResult::LockedOut {
                    retry_after_secs: rem,
                };
            }
            self.failures.remove(&peer_ip);
        }

        let matched = provided_pin
            .map(str::trim)
            .is_some_and(|p| !self.pin.is_empty() && constant_time_str_eq(p, &self.pin));

        if matched {
            self.failures.remove(&peer_ip);
            return PinVerifyResult::Allowed;
        }

        let entry = self.failures.entry(peer_ip).or_insert((0, None));
        entry.0 += 1;
        if entry.0 >= MAX_PIN_FAILURES {
            entry.1 = Some(now + Duration::from_secs(PIN_LOCKOUT_SECS));
            PinVerifyResult::LockedOut {
                retry_after_secs: PIN_LOCKOUT_SECS,
            }
        } else {
            PinVerifyResult::WrongPin {
                remaining_attempts: MAX_PIN_FAILURES - entry.0,
            }
        }
    }
}

fn constant_time_str_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[derive(Debug, Clone, Copy)]
pub struct ApprovalDecision {
    pub allow: bool,
    pub remember: bool,
}

/// Manages host-side connection approval for guests / unknown devices.
/// Same-account devices and remembered trusted devices are auto-approved.
pub struct ApprovalGate {
    next_id: AtomicU64,
    trusted_devices: Mutex<HashSet<String>>,
    blocked_devices: Mutex<HashSet<String>>,
    pending: Mutex<HashMap<u64, oneshot::Sender<ApprovalDecision>>>,
}

impl Default for ApprovalGate {
    fn default() -> Self {
        Self::new(HashSet::new())
    }
}

impl ApprovalGate {
    pub fn new(trusted_devices: HashSet<String>) -> Self {
        Self {
            next_id: AtomicU64::new(1),
            trusted_devices: Mutex::new(trusted_devices),
            blocked_devices: Mutex::new(HashSet::new()),
            pending: Mutex::new(HashMap::new()),
        }
    }

    pub fn is_blocked(&self, from_device_id: &str) -> bool {
        self.blocked_devices
            .lock()
            .map(|set| set.contains(from_device_id))
            .unwrap_or(false)
    }

    pub fn replace_devices(&self, trusted: HashSet<String>, blocked: HashSet<String>) {
        if let Ok(mut set) = self.trusted_devices.lock() {
            *set = trusted;
        }
        if let Ok(mut set) = self.blocked_devices.lock() {
            *set = blocked;
        }
    }

    pub fn block_device(&self, device_id: &str) {
        if let Ok(mut set) = self.blocked_devices.lock() {
            set.insert(device_id.to_string());
        }
        if let Ok(mut set) = self.trusted_devices.lock() {
            set.remove(device_id);
        }
    }

    pub fn is_auto_trusted(
        &self,
        host_owner_sub: &str,
        from_user_sub: &str,
        from_device_id: &str,
    ) -> bool {
        if !host_owner_sub.is_empty() && host_owner_sub == from_user_sub {
            return true;
        }
        self.trusted_devices
            .lock()
            .map(|set| set.contains(from_device_id))
            .unwrap_or(false)
    }

    pub fn resolve(&self, request_id: u64, decision: ApprovalDecision) -> bool {
        let tx = self
            .pending
            .lock()
            .ok()
            .and_then(|mut map| map.remove(&request_id));
        if let Some(tx) = tx {
            let _ = tx.send(decision);
            true
        } else {
            false
        }
    }

    pub async fn request_approval<F>(
        &self,
        from_device: &str,
        from_user: &str,
        perms: ClientPermissions,
        timeout: Duration,
        emit_event: F,
    ) -> bool
    where
        F: FnOnce(HostEvent),
    {
        let request_id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        if let Ok(mut map) = self.pending.lock() {
            map.insert(request_id, tx);
        }

        emit_event(HostEvent::ApprovalRequest {
            request_id,
            from_device: from_device.to_string(),
            from_user: from_user.to_string(),
            perms,
        });

        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(dec)) => {
                if dec.allow && dec.remember {
                    if let Ok(mut set) = self.trusted_devices.lock() {
                        set.insert(from_device.to_string());
                    }
                }
                dec.allow
            }
            _ => {
                if let Ok(mut map) = self.pending.lock() {
                    map.remove(&request_id);
                }
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;
    use std::sync::Arc;

    #[test]
    fn lan_pin_gate_allows_correct_pin() {
        let mut gate = LanPinGate::new(true, "123456".into());
        let ip = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10));
        assert_eq!(
            gate.verify(ip, Some("123456"), Instant::now()),
            PinVerifyResult::Allowed
        );
    }

    #[test]
    fn lan_pin_gate_rejects_wrong_pin_and_locks_out_after_3_attempts() {
        let mut gate = LanPinGate::new(true, "654321".into());
        let ip = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20));
        let t0 = Instant::now();

        assert_eq!(
            gate.verify(ip, Some("000000"), t0),
            PinVerifyResult::WrongPin {
                remaining_attempts: 2
            }
        );
        assert_eq!(
            gate.verify(ip, None, t0),
            PinVerifyResult::WrongPin {
                remaining_attempts: 1
            }
        );
        assert!(matches!(
            gate.verify(ip, Some("111111"), t0),
            PinVerifyResult::LockedOut {
                retry_after_secs: 60
            }
        ));
        // Even correct PIN is rejected while locked out
        assert!(matches!(
            gate.verify(ip, Some("654321"), t0 + Duration::from_secs(10)),
            PinVerifyResult::LockedOut { .. }
        ));
        // Unlocks after 60 seconds
        assert_eq!(
            gate.verify(ip, Some("654321"), t0 + Duration::from_secs(61)),
            PinVerifyResult::Allowed
        );
    }

    #[test]
    fn lan_pin_gate_rejects_when_disabled() {
        let mut gate = LanPinGate::new(false, "123456".into());
        let ip = IpAddr::V4(Ipv4Addr::LOCALHOST);
        assert_eq!(
            gate.verify(ip, Some("123456"), Instant::now()),
            PinVerifyResult::Disabled
        );
    }

    #[tokio::test]
    async fn approval_gate_auto_trusts_same_account_and_remembers_guest() {
        let gate = Arc::new(ApprovalGate::default());
        assert!(gate.is_auto_trusted("alice", "alice", "any-dev"));
        assert!(!gate.is_auto_trusted("alice", "bob", "bob-phone"));

        let g2 = Arc::clone(&gate);
        let approved = gate
            .request_approval(
                "bob-phone",
                "bob",
                ClientPermissions::VIEW_STREAM,
                Duration::from_secs(1),
                move |ev| {
                    if let HostEvent::ApprovalRequest { request_id, .. } = ev {
                        g2.resolve(
                            request_id,
                            ApprovalDecision {
                                allow: true,
                                remember: true,
                            },
                        );
                    }
                },
            )
            .await;
        assert!(approved);
        assert!(gate.is_auto_trusted("alice", "bob", "bob-phone"));
    }

    #[tokio::test]
    async fn approval_gate_denies_on_reject_or_timeout() {
        let gate = Arc::new(ApprovalGate::default());
        let timed_out = gate
            .request_approval(
                "stranger",
                "eve",
                ClientPermissions::VIEW_STREAM,
                Duration::from_millis(30),
                |_| {},
            )
            .await;
        assert!(!timed_out);

        let g2 = Arc::clone(&gate);
        let rejected = gate
            .request_approval(
                "stranger",
                "eve",
                ClientPermissions::VIEW_STREAM,
                Duration::from_secs(1),
                move |ev| {
                    if let HostEvent::ApprovalRequest { request_id, .. } = ev {
                        g2.resolve(
                            request_id,
                            ApprovalDecision {
                                allow: false,
                                remember: false,
                            },
                        );
                    }
                },
            )
            .await;
        assert!(!rejected);
    }
}
