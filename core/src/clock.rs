use std::time::Duration;

use chrono::NaiveDateTime;

/// A moment as the core sees it: monotonic time for durations (debounce, timeouts, watchdog) and
/// local wall time for which calendar day Statistics credit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    pub mono: Duration,
    pub local: NaiveDateTime,
}

impl Clock {
    pub fn new(mono: Duration, local: NaiveDateTime) -> Self {
        Self { mono, local }
    }

    /// This moment advanced by `d` on both clocks.
    pub fn plus(self, d: Duration) -> Self {
        Self { mono: self.mono + d, local: self.local + chrono::Duration::from_std(d).unwrap_or_default() }
    }
}
