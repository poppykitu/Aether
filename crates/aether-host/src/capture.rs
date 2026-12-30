use std::time::Duration;

/// Abstract desktop capture source (DXGI Desktop Duplication on Windows, mock in tests).
pub trait CaptureSource {
    type Frame;

    /// Acquires the next frame, waiting up to `timeout_ms`.
    /// Returns `Ok(None)` when no desktop change occurred within `timeout_ms`.
    fn acquire_frame(&mut self, timeout_ms: u32) -> Result<Option<Self::Frame>, i32>;

    /// Releases the currently acquired frame back to the capture backend.
    fn release_frame(&mut self);

    /// Recreates the underlying capture session after a transient desktop switch
    /// (UAC prompt, lock screen, display mode change, `DXGI_ERROR_ACCESS_LOST`).
    fn recreate(&mut self) -> Result<(), String>;
}

/// Result of [`acquire_with_recovery`].
#[derive(Debug, PartialEq, Eq)]
pub enum AcquireOutcome<F> {
    /// Normal frame acquired without needing recovery.
    Frame(F),
    /// Frame acquired after recreating the capture source; caller must reset its encoder & request IDR.
    RecoveredFrame(F),
    /// No frame available within timeout (desktop idle).
    Timeout,
    /// Recovery succeeded and desktop is currently idle; caller should still reset its encoder & request IDR.
    RecoveredIdle,
    /// Unrecoverable capture failure after exhausting recovery retries.
    Fatal(i32),
}

/// Policy controlling exponential backoff when recovering from DXGI `ACCESS_LOST` / transient errors.
#[derive(Debug, Clone, Copy)]
pub struct RecoveryPolicy {
    pub max_retries: u32,
    pub base_backoff: Duration,
    pub max_backoff: Duration,
}

impl Default for RecoveryPolicy {
    fn default() -> Self {
        Self {
            max_retries: 20,
            base_backoff: Duration::from_millis(80),
            max_backoff: Duration::from_millis(600),
        }
    }
}

/// Acquires a frame from `source`, automatically recreating the capture session with exponential
/// backoff if a transient error (e.g. UAC / lock screen / display mode change) occurs.
pub async fn acquire_with_recovery<S: CaptureSource>(
    source: &mut S,
    timeout_ms: u32,
    policy: RecoveryPolicy,
) -> AcquireOutcome<S::Frame> {
    match source.acquire_frame(timeout_ms) {
        Ok(Some(frame)) => AcquireOutcome::Frame(frame),
        Ok(None) => AcquireOutcome::Timeout,
        Err(first_err) => {
            let mut backoff = policy.base_backoff;
            let mut last_err = first_err;
            for attempt in 1..=policy.max_retries {
                tracing::warn!(
                    "Capture error ({last_err}); attempting DXGI recovery {attempt}/{} after {:?}",
                    policy.max_retries,
                    backoff
                );
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(policy.max_backoff);

                if let Err(msg) = source.recreate() {
                    tracing::warn!("Capture recreate attempt {attempt} failed: {msg}");
                    continue;
                }

                match source.acquire_frame(timeout_ms) {
                    Ok(Some(frame)) => {
                        tracing::info!("Capture recovered with fresh frame on attempt {attempt}");
                        return AcquireOutcome::RecoveredFrame(frame);
                    }
                    Ok(None) => {
                        tracing::info!("Capture recovered (desktop idle) on attempt {attempt}");
                        return AcquireOutcome::RecoveredIdle;
                    }
                    Err(e) => {
                        last_err = e;
                    }
                }
            }
            AcquireOutcome::Fatal(last_err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockCapture {
        script: Vec<Result<Option<u32>, i32>>,
        recreate_fail_count: u32,
        recreate_calls: u32,
    }

    impl CaptureSource for MockCapture {
        type Frame = u32;

        fn acquire_frame(&mut self, _timeout_ms: u32) -> Result<Option<Self::Frame>, i32> {
            if self.script.is_empty() {
                Ok(None)
            } else {
                self.script.remove(0)
            }
        }

        fn release_frame(&mut self) {}

        fn recreate(&mut self) -> Result<(), String> {
            self.recreate_calls += 1;
            if self.recreate_calls <= self.recreate_fail_count {
                Err("desktop locked".into())
            } else {
                Ok(())
            }
        }
    }

    #[tokio::test]
    async fn recovers_after_transient_access_lost() {
        let mut cap = MockCapture {
            script: vec![Err(-2005270490), Ok(Some(42))],
            recreate_fail_count: 1,
            recreate_calls: 0,
        };
        let policy = RecoveryPolicy {
            max_retries: 4,
            base_backoff: Duration::from_millis(1),
            max_backoff: Duration::from_millis(4),
        };
        let outcome = acquire_with_recovery(&mut cap, 16, policy).await;
        assert_eq!(outcome, AcquireOutcome::RecoveredFrame(42));
        assert_eq!(cap.recreate_calls, 2);
    }

    #[tokio::test]
    async fn returns_fatal_when_recovery_exhausted() {
        let mut cap = MockCapture {
            script: vec![Err(-1), Err(-2), Err(-3)],
            recreate_fail_count: 0,
            recreate_calls: 0,
        };
        let policy = RecoveryPolicy {
            max_retries: 2,
            base_backoff: Duration::from_millis(1),
            max_backoff: Duration::from_millis(2),
        };
        let outcome = acquire_with_recovery(&mut cap, 16, policy).await;
        assert_eq!(outcome, AcquireOutcome::Fatal(-3));
        assert_eq!(cap.recreate_calls, 2);
    }
}
