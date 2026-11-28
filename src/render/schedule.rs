//! Backend-independent frame pacing. Never accumulate catch-up frames.
use std::time::{Duration, Instant};
#[derive(Debug)]
pub struct FrameClock {
    period: Duration,
    next: Instant,
    pending: Option<Instant>,
}
impl FrameClock {
    pub fn new(refresh_millihertz: i32, now: Instant) -> Self {
        let refresh = if refresh_millihertz > 0 {
            refresh_millihertz as u64
        } else {
            60_000
        };
        Self {
            period: Duration::from_nanos(1_000_000_000_000 / refresh),
            next: now,
            pending: None,
        }
    }
    pub fn ready(&self, now: Instant) -> bool {
        self.pending.is_none() && now >= self.next
    }
    pub fn rendered(&mut self, now: Instant, queued: bool) {
        self.next = now + self.period;
        self.pending = queued.then_some(now);
    }
    pub fn presented(&mut self) {
        self.pending = None;
    }
    pub fn timed_out(&self, now: Instant, timeout: Duration) -> bool {
        self.pending
            .is_some_and(|start| now.saturating_duration_since(start) > timeout)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn page_flip_gates_next_frame() {
        let now = Instant::now();
        let mut clock = FrameClock::new(60_000, now);
        assert!(clock.ready(now));
        clock.rendered(now, true);
        assert!(!clock.ready(now + Duration::from_secs(1)));
        clock.presented();
        assert!(clock.ready(now + Duration::from_secs(1)));
    }
    #[test]
    fn idle_frame_is_throttled_without_pending_flip() {
        let now = Instant::now();
        let mut clock = FrameClock::new(0, now);
        clock.rendered(now, false);
        assert!(!clock.ready(now));
        assert!(clock.ready(now + Duration::from_millis(17)));
        assert!(!clock.timed_out(now + Duration::from_secs(5), Duration::from_secs(3)));
    }
    #[test]
    fn stalled_flip_has_bounded_timeout() {
        let now = Instant::now();
        let mut clock = FrameClock::new(144_000, now);
        clock.rendered(now, true);
        assert!(!clock.timed_out(now + Duration::from_secs(3), Duration::from_secs(3)));
        assert!(clock.timed_out(now + Duration::from_secs(4), Duration::from_secs(3)));
        clock.presented();
        assert!(!clock.timed_out(now + Duration::from_secs(4), Duration::from_secs(3)));
    }
    #[test]
    fn delayed_frame_does_not_create_catchup_burst() {
        let now = Instant::now();
        let mut clock = FrameClock::new(60_000, now);
        let late = now + Duration::from_secs(10);
        clock.rendered(late, false);
        assert!(!clock.ready(late));
        assert!(clock.ready(late + Duration::from_millis(17)));
    }
}
