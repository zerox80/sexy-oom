//! The watch itself: measure and decide whether to act now.

mod act;
mod early;
mod engage;
#[cfg(test)]
mod tests;

use super::budget::Budget;
use super::census::census;
use super::limits::{critical, high, GAP_CRITICAL, LOOKBACK, SNAPSHOT, SNAPSHOTS};
use super::scope::Scope;
use super::snapshot::{snapshot, Sizes, Snapshot};
use super::stall::Stall;
use super::trend::Trend;
use crate::metrics::Kernel;
use crate::policy::WATCH;
use crate::Result;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub struct Watch {
    kill_at: u8,
    pub(super) budget: Budget,
    scan_after: Duration,
    snap_after: Duration,
    /// The regular look of every 30 s and when it was taken.
    history: VecDeque<(Duration, Snapshot)>,
    /// The censuses of the last seconds, taken while RAM falls fast towards the line.
    early: VecDeque<(Duration, Snapshot)>,
    /// When the last of them was taken, kept or not.
    counted: Option<Duration>,
    warned: Option<String>,
    was_critical: bool,
    trend: Trend,
    /// Bytes per second by which available RAM fell at the last measurement.
    fall: u64,
    /// The same, but only as far as RAM is still falling at this very moment.
    pace: u64,
    /// The highest pace of the last seconds and when it was measured.
    rush: (Duration, u64),
    stall: Stall,
    /// The group hit last, when, and how many of its processes are hit at least
    /// if it is up again right away.
    streak: Option<(String, Duration, usize)>,
    /// Text for a desktop notice. The service collects it after every round.
    pub notice: Option<String>,
}

impl Watch {
    pub fn new(kill_at: u8) -> Self {
        Self {
            kill_at,
            budget: Budget::default(),
            scan_after: Duration::ZERO,
            snap_after: Duration::ZERO,
            history: VecDeque::new(),
            early: VecDeque::new(),
            counted: None,
            warned: None,
            was_critical: false,
            trend: Trend::default(),
            fall: 0,
            pace: 0,
            rush: (Duration::ZERO, 0),
            stall: Stall::default(),
            streak: None,
            notice: None,
        }
    }

    /// Nothing to do that would help. Report once and look less often.
    fn hold(&mut self, now: Duration, key: &str, text: String) {
        // As long as nothing can change, do not count all processes every second.
        self.scan_after = now + Duration::from_secs(5);
        if self.warned.as_deref() != Some(key) {
            eprintln!("{text}");
            self.notice = Some(text);
            self.warned = Some(key.to_owned());
        }
    }

    /// Below the line, note every 30 s how large each group is.
    fn remember(&mut self, k: &Kernel, scope: &Scope, now: Duration, total: u64) {
        self.warned = None;
        self.was_critical = false;
        if now < self.snap_after {
            return;
        }
        self.snap_after = now + SNAPSHOT;
        if let Ok(groups) = census(&k.proc, scope, total) {
            if self.history.len() == SNAPSHOTS {
                self.history.pop_front();
            }
            self.history.push_back((now, snapshot(&groups)));
        }
    }

    /// The sizes all processes had at the newest regular look that is neither too
    /// fresh nor too old for a comparison. Right after the start no look is that old
    /// yet. Then the oldest of the fresh ones has to do.
    fn settled(&self, now: Duration) -> Option<Sizes> {
        let age = |then: &Duration| now.saturating_sub(*then);
        self.history
            .iter()
            .rev()
            .find(|(then, _)| LOOKBACK.contains(&age(then)))
            .or_else(|| {
                self.history
                    .iter()
                    .find(|(then, _)| age(then) < *LOOKBACK.start())
            })
            .map(|(_, look)| look.sizes.clone())
    }

    /// The highest pace of the fall in the last seconds. The measuring interval
    /// follows it.
    pub const fn falling(&self) -> u64 {
        self.rush.1
    }

    /// One round. `true` if signals were sent.
    pub fn tick(
        &mut self,
        k: &Kernel,
        scope: &Scope,
        clock: Instant,
        total: u64,
        available: u64,
    ) -> Result<bool> {
        let now = clock.elapsed();
        self.fall = self.trend.fall(now, available);
        self.pace = self.fall.min(self.trend.recent(now, available));
        if self.fall >= self.rush.1 || now.saturating_sub(self.rush.0) > Duration::from_secs(WATCH)
        {
            self.rush = (now, self.fall);
        }
        self.trend.push(now, available);
        if !high(total, available, self.kill_at) {
            self.remember(k, scope, now, total);
            return self.foresee(k, scope, clock, total, available);
        }
        let urgent = critical(total, available, self.kill_at);
        let escalated = urgent && !self.was_critical;
        self.was_critical = urgent;
        if (now < self.scan_after && !escalated) || !self.budget.rested(now, urgent) {
            return Ok(false);
        }
        // At critical RAM look again as soon as an action is possible.
        let pause = if urgent {
            GAP_CRITICAL
        } else {
            Duration::from_secs(1)
        };
        self.scan_after = now + pause;
        self.engage(k, scope, clock, total, urgent)
    }
}
