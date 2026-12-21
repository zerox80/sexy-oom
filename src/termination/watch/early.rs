//! Before the line: count ahead of time and, if RAM is racing towards it, act already.

use super::act::{share, Level, Target};
use super::Watch;
use crate::metrics::{ram, Kernel};
use crate::policy::{LEAD, WATCH};
use crate::termination::census::{census, Census};
use crate::termination::limits::{high, line, margin, EARLY_EVERY, EARLY_SPAN, GRACE};
use crate::termination::scope::Scope;
use crate::termination::snapshot::{snapshot, Snapshot};
use crate::termination::stall::stalled_us;
use crate::termination::verdict::{grown, Verdict};
use crate::{read, Result};
use std::time::{Duration, Instant};

/// Why an action before the line is due.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cause {
    /// At the pace of this moment the line is reached within `LEAD` seconds.
    Racing,
    /// RAM was racing towards the line and now the machine is stalling: the kernel
    /// cannot free memory as fast as it is taken. That slows the fall, but it is
    /// exactly what makes the desktop lag.
    Stalled,
}

impl Watch {
    /// At this pace the reserve below the line would not last one grace period.
    fn fast(&self, total: u64, pace: u64) -> bool {
        pace.saturating_mul(GRACE.as_secs()) >= line(total, self.kill_at)
    }

    /// Whether this much room above the line calls for an action already. For a
    /// stall the highest pace of the last seconds counts, and it reaches as far as
    /// the close watch does.
    fn cause(&self, total: u64, room: u64, choking: bool) -> Option<Cause> {
        let (pace, rush) = (self.pace, self.rush.1);
        if self.fast(total, pace) && room <= pace.saturating_mul(LEAD) {
            Some(Cause::Racing)
        } else if choking && self.fast(total, rush) && room <= rush.saturating_mul(WATCH) {
            Some(Cause::Stalled)
        } else {
            None
        }
    }

    /// Tasks were waiting for memory for most of the last moments. Without PSI
    /// that cannot be told, and it counts as no.
    fn choking(&mut self, pressure: Option<&str>, now: Duration) -> bool {
        pressure
            .and_then(stalled_us)
            .is_some_and(|stalled| self.stall.choking(now, stalled))
    }

    /// If RAM has been falling so fast that the line is only seconds away, count
    /// now already and keep the last few censuses. At the line the comparison then
    /// shows at once who is growing. If the line is less than a second away, or the
    /// machine is stalling, the comparison is made right here: a group that provably
    /// fills RAM this fast is hit before the line.
    pub(super) fn foresee(
        &mut self,
        k: &Kernel,
        scope: &Scope,
        clock: Instant,
        (total, available): (u64, u64),
        pressure: Option<&str>,
    ) -> Result<bool> {
        let now = clock.elapsed();
        let room = available.saturating_sub(line(total, self.kill_at));
        let rush = self.rush.1;
        if rush < margin(total) || room > rush.saturating_mul(WATCH) {
            return Ok(false);
        }
        let choking = self.choking(pressure, now);
        let near = self.cause(total, room, choking).is_some() && self.budget.may_lead(now);
        let wait = if near {
            *EARLY_SPAN.start()
        } else {
            EARLY_EVERY
        };
        if self
            .counted
            .is_some_and(|then| now.saturating_sub(then) < wait)
        {
            return Ok(false);
        }
        let Ok(groups) = census(k, scope, total) else {
            return Ok(false);
        };
        self.counted = Some(now);
        self.early
            .retain(|(then, _)| now.saturating_sub(*then) <= *EARLY_SPAN.end());
        if near && self.lead(k, scope, clock, &groups, choking)? {
            self.early.clear();
            return Ok(true);
        }
        let fresh = |(then, _): &(Duration, Snapshot)| now.saturating_sub(*then) < EARLY_EVERY;
        if !self.early.back().is_some_and(fresh) {
            self.early.push_back((now, snapshot(&groups)));
        }
        Ok(false)
    }

    /// Act before the line if the censuses kept name a group that sexy-oom may end.
    /// A guess or a group it may not end waits for the line.
    fn lead(
        &mut self,
        k: &Kernel,
        scope: &Scope,
        clock: Instant,
        groups: &Census,
        choking: bool,
    ) -> Result<bool> {
        let now = clock.elapsed();
        let age = |then: &Duration| now.saturating_sub(*then);
        let ms = |then: &Duration| u64::try_from(age(then).as_millis()).unwrap_or(u64::MAX);
        // Who is growing right now: the comparison with the newest census that is
        // old enough for it.
        let mut newest = self.early.iter().rev();
        let Some((then, recent)) = newest.find(|(then, _)| age(then) >= *EARLY_SPAN.start()) else {
            return Ok(false);
        };
        let floor = share(self.pace, ms(then));
        let Some(Verdict::Culprit(group)) = grown(groups, &recent.groups, floor) else {
            return Ok(false);
        };
        // Which of its processes: the comparison with the oldest one. A process the
        // stall has just slowed down still shows its growth there.
        let Some((first, oldest)) = self.early.front() else {
            return Ok(false);
        };
        let before = oldest.sizes.clone();
        // Measure again after counting: only the state of this moment decides.
        let (total, available) = ram(&read(&k.proc.join("meminfo"))?)?;
        let room = available.saturating_sub(line(total, self.kill_at));
        let Some(cause) = self.cause(total, room, choking) else {
            return Ok(false);
        };
        let stalled = cause == Cause::Stalled;
        if stalled {
            // In a stall many things move. Only the group that also stands for the
            // race of the last seconds is hit, not whoever happens to grow now.
            let raced = grown(groups, &oldest.groups, share(self.rush.1, ms(first)));
            if raced != Some(Verdict::Culprit(group.clone())) {
                return Ok(false);
            }
        }
        let level = Level {
            total,
            available,
            fall: if stalled { self.rush.1 } else { self.pace },
            fast: true,
            high: high(total, available, self.kill_at),
            stalled,
            hanging: None,
        };
        let target = Target {
            group,
            guess: false,
            before: Some(before),
            earlier: self.settled(now),
        };
        self.strike(k, scope, clock, groups, target, &level)
    }
}
