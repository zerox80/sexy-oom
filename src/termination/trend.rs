//! How fast available RAM is falling right now.

use std::collections::VecDeque;
use std::time::Duration;

/// Older measurements say nothing about the pace of this moment.
const SPAN: Duration = Duration::from_millis(1200);

/// Two measurements closer together than this are only noise.
const LEAST: Duration = Duration::from_millis(80);

#[derive(Default)]
pub(super) struct Trend {
    samples: VecDeque<(Duration, u64)>,
}

/// Bytes per second since this sample, if it is neither too fresh nor too old.
fn rate(now: Duration, available: u64, (then, before): &(Duration, u64)) -> Option<u64> {
    let age = now.saturating_sub(*then);
    (LEAST..=SPAN).contains(&age).then(|| {
        let lost = u128::from(before.saturating_sub(available));
        u64::try_from(lost * 1000 / age.as_millis()).unwrap_or(u64::MAX)
    })
}

impl Trend {
    pub(super) fn push(&mut self, now: Duration, available: u64) {
        while self
            .samples
            .front()
            .is_some_and(|(then, _)| now.saturating_sub(*then) > SPAN)
        {
            self.samples.pop_front();
        }
        self.samples.push_back((now, available));
    }

    /// Bytes per second by which available RAM fell lately. Measured against the
    /// oldest usable sample, so a short spike does not count. If RAM is rising or
    /// there is no older sample, it is 0.
    pub(super) fn fall(&self, now: Duration, available: u64) -> u64 {
        let mut old = self.samples.iter();
        old.find_map(|sample| rate(now, available, sample))
            .unwrap_or(0)
    }

    /// The same against the newest usable sample. If the fall has just stopped,
    /// it shows here first.
    pub(super) fn recent(&self, now: Duration, available: u64) -> u64 {
        let mut new = self.samples.iter().rev();
        new.find_map(|sample| rate(now, available, sample))
            .unwrap_or(0)
    }
}
