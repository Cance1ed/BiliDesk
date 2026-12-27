use std::time::{Duration, Instant};

#[derive(Debug, PartialEq)]
pub enum Action {
    Wait,
    Refresh,
    Fallback,
    Skip,
}

#[derive(Default)]
pub struct Watchdog {
    pub buffering: bool,
    since: Option<Instant>,
    last: f64,
    checkpoint: f64,
    attempts: u8,
}

impl Watchdog {
    // Keep the retry budget across decoder changes and desktop sleep, but
    // do not charge suspended time or a fresh player's startup to a stall.
    pub fn restarted(&self, position: f64) -> Self {
        Self {
            last: position,
            checkpoint: self.checkpoint.max(position),
            attempts: self.attempts,
            ..Default::default()
        }
    }

    pub fn progress(&mut self, position: f64, now: Instant) -> bool {
        if position > self.last + 0.01 {
            self.last = position;
            if self.since.is_some() {
                self.since = Some(now);
            }
        }
        // A seek or a playback-restart event alone is not evidence of recovery.
        if position >= self.checkpoint + 5.0 {
            self.checkpoint = position;
            self.attempts = 0;
            return true;
        }
        false
    }

    pub fn check(&mut self, playing: bool, now: Instant) -> Action {
        if !playing {
            self.since = None;
            return Action::Wait;
        }
        let since = self.since.get_or_insert(now);
        // The combined FFmpeg pipe has no mpv demuxer cache. It can stall
        // without raising paused-for-cache, so also bound that wait.
        let limit = Duration::from_secs(if self.buffering { 6 } else { 12 });
        if now.duration_since(*since) < limit {
            return Action::Wait;
        }
        self.since = None;
        self.attempts = self.attempts.saturating_add(1);
        match self.attempts {
            1 => Action::Refresh,
            2 => Action::Fallback,
            _ => Action::Skip,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;

    #[test]
    fn buffer_underrun_retries_at_saved_position_and_bounds_failures() {
        let start = Instant::now();
        let mut w = Watchdog::default();
        w.progress(77.966667, start);
        for action in [Refresh, Fallback, Skip] {
            w.buffering = true;
            assert_eq!(w.check(true, start), Wait);
            w.progress(77.966667, start + Duration::from_secs(4));
            assert_eq!(w.check(true, start + Duration::from_secs(5)), Wait);
            assert_eq!(w.check(true, start + Duration::from_secs(6)), action);
            w = w.restarted(77.966667);
            assert!(!w.buffering);
        }
    }

    #[test]
    fn paused_time_is_free_and_real_progress_renews_budget() {
        let at = |n| Duration::from_secs(n);
        let t = Instant::now();
        let mut w = Watchdog::default();
        assert_eq!(w.check(true, t), Wait);
        assert_eq!(w.check(false, t + at(7)), Wait);
        assert_eq!(w.check(true, t + at(4500)), Wait);
        assert_eq!(w.check(true, t + at(4511)), Wait);
        assert_eq!(w.check(true, t + at(4512)), Refresh);
        w = w.restarted(30.);
        w.check(true, t + at(4515));
        assert!(!w.progress(31., t + at(4516)));
        assert!(w.progress(35., t + at(4520)));
        w.buffering = true;
        assert_eq!(w.check(true, t + at(4525)), Wait);
        assert_eq!(w.check(true, t + at(4526)), Refresh);
    }
}
