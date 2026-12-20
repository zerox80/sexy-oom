//! Whether the machine is stalling on memory right now (PSI).

use std::collections::VecDeque;
use std::time::Duration;

/// A stall is judged over at least this much time.
const LEAST: Duration = Duration::from_millis(150);

/// Older readings say nothing about this moment.
const SPAN: Duration = Duration::from_secs(1);

/// The total of the `some` line in `/proc/pressure/memory`: the microseconds since
/// boot during which at least one task had to wait for memory.
pub(super) fn stalled_us(raw: &str) -> Option<u64> {
    raw.lines()
        .find(|line| line.split_whitespace().next() == Some("some"))?
        .split_whitespace()
        .find_map(|field| field.strip_prefix("total="))?
        .parse()
        .ok()
}

#[derive(Default)]
pub(super) struct Stall {
    readings: VecDeque<(Duration, u64)>,
}

impl Stall {
    /// Note a reading. `true` if tasks were waiting for memory for at least half of
    /// the time since the newest reading that is old enough. That is the point where
    /// the kernel cannot free memory as fast as it is taken, and the desktop lags.
    pub(super) fn choking(&mut self, now: Duration, stalled: u64) -> bool {
        while self
            .readings
            .front()
            .is_some_and(|(then, _)| now.saturating_sub(*then) > SPAN)
        {
            self.readings.pop_front();
        }
        let mut older = self.readings.iter().rev();
        let found = older.find_map(|(then, before)| {
            let age = now.saturating_sub(*then);
            (age >= LEAST).then(|| {
                let waited = u128::from(stalled.saturating_sub(*before));
                waited.saturating_mul(2) >= age.as_micros()
            })
        });
        self.readings.push_back((now, stalled));
        found.unwrap_or(false)
    }
}
