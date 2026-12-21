//! Whether the machine is stalling on memory right now, or even hanging (PSI).

use super::limits::HANG_SPAN;
use std::collections::VecDeque;
use std::time::Duration;

/// A stall is judged over at least this much time.
const LEAST: Duration = Duration::from_millis(150);

/// Older readings say nothing about this moment.
const SPAN: Duration = Duration::from_secs(1);

/// A hang has to be going on at this moment too, judged over this much time.
const MOMENT: Duration = Duration::from_secs(1);

fn total_us(raw: &str, kind: &str) -> Option<u64> {
    raw.lines()
        .find(|line| line.split_whitespace().next() == Some(kind))?
        .split_whitespace()
        .find_map(|field| field.strip_prefix("total="))?
        .parse()
        .ok()
}

/// The total of the `some` line in `/proc/pressure/memory`: the microseconds since
/// boot during which at least one task had to wait for memory.
pub(super) fn stalled_us(raw: &str) -> Option<u64> {
    total_us(raw, "some")
}

/// The total of the `full` line: the microseconds since boot during which every task
/// that had something to do was waiting for memory, so nothing went on at all.
pub(super) fn frozen_us(raw: &str) -> Option<u64> {
    total_us(raw, "full")
}

/// Whether the waiting between two readings makes up at least half of the time.
pub(super) fn mostly(age: Duration, before: u64, after: u64) -> bool {
    let waited = u128::from(after.saturating_sub(before));
    waited.saturating_mul(2) >= age.as_micros()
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
            (age >= LEAST).then(|| mostly(age, *before, stalled))
        });
        self.readings.push_back((now, stalled));
        found.unwrap_or(false)
    }
}

/// Follows for how long the whole machine has been standing still for memory. A stall
/// of a moment is normal while the kernel moves something to zram or back. A hang is
/// different: the programs in use need more memory than there is, the kernel swaps the
/// same pages out and in all the time, and nothing gets done any more. Available RAM
/// neither has to fall for that nor to reach the line.
#[derive(Default)]
pub(super) struct Hang {
    readings: VecDeque<(Duration, u64)>,
    since: Option<Duration>,
}

impl Hang {
    /// Note a reading of `frozen_us`. If the machine is hanging, for how long already.
    pub(super) fn lasting(&mut self, now: Duration, frozen: u64) -> Option<Duration> {
        self.readings.push_back((now, frozen));
        let age = |then: Duration| now.saturating_sub(then);
        // Exactly one reading that is old enough stays as the base.
        while self
            .readings
            .get(1)
            .is_some_and(|(then, _)| age(*then) >= HANG_SPAN)
        {
            self.readings.pop_front();
        }
        let base = self.readings.front();
        let Some((start, _)) = base.filter(|(then, before)| {
            let age = age(*then);
            age >= HANG_SPAN && mostly(age, *before, frozen)
        }) else {
            self.since = None;
            return None;
        };
        let since = *self.since.get_or_insert(*start);
        // If it has just got better by itself, there is nothing to do any more.
        let mut newest = self.readings.iter().rev();
        newest
            .find(|(then, _)| age(*then) >= MOMENT)
            .is_some_and(|(then, before)| mostly(age(*then), *before, frozen))
            .then(|| age(since))
    }

    /// Start over: after an action the machine gets time to recover.
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }
}
