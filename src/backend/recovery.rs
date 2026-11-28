//! Bounded, non-blocking graphics recovery. External topology events reset it.
use std::time::{Duration, Instant};
#[derive(Default, Debug)]
pub struct Recovery {
    failures: u8,
    deadline: Option<Instant>,
}
impl Recovery {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn failed(&mut self, now: Instant) {
        self.failures = self.failures.saturating_add(1);
        self.deadline = match self.failures {
            1..=3 => Some(now + Duration::from_millis(250 << (self.failures - 1))),
            _ => None,
        };
    }
    pub fn take_due(&mut self, now: Instant) -> bool {
        if self.deadline.is_some_and(|deadline| now >= deadline) {
            self.deadline = None;
            true
        } else {
            false
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retries_are_delayed_and_consumed_once() {
        let now = Instant::now();
        let mut recovery = Recovery::default();
        recovery.failed(now);
        assert!(!recovery.take_due(now));
        assert!(recovery.take_due(now + Duration::from_millis(250)));
        assert!(!recovery.take_due(now + Duration::from_secs(1)));
    }
    #[test]
    fn exhaustion_waits_for_external_reset() {
        let now = Instant::now();
        let mut recovery = Recovery::default();
        for attempt in 1..=4 {
            recovery.failed(now);
            assert_eq!(
                recovery.take_due(now + Duration::from_secs(2)),
                attempt <= 3
            );
        }
        recovery.reset();
        recovery.failed(now);
        assert!(recovery.take_due(now + Duration::from_millis(250)));
    }
}
