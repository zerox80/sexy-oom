//! An action at the line: find the culprit, then hand over to the strike.

use super::act::{share, Level, Target};
use super::Watch;
use crate::metrics::{ram, Kernel};
use crate::termination::census::{census, Census};
use crate::termination::limits::{
    critical, high, used_percent, EARLY_SPAN, GRACE, MAX_ACTIONS, PROBE_MS,
};
use crate::termination::scope::Scope;
use crate::termination::snapshot::{snapshot, Sizes, Snapshot};
use crate::termination::verdict::{blocked_text, decide, grown, nothing_text, Verdict};
use crate::{read, Result};
use std::thread::sleep;
use std::time::{Duration, Instant};

impl Watch {
    /// When RAM falls fast, what counts is who is growing at this moment, not the
    /// history of the last minutes. The comparison is made with the newest census
    /// from before the line. If that one is too fresh, the one before it is taken,
    /// or the rest up to its minimum age is waited out and a second census taken.
    /// If there is none, the first census is the base and the second follows after
    /// a short pause. Which processes have grown is read from the oldest one: a
    /// process the kernel has just slowed down still shows its growth there.
    fn racing(
        &mut self,
        k: &Kernel,
        scope: &Scope,
        level: &Level,
        clock: Instant,
        groups: &mut Census,
    ) -> Result<Option<(Verdict, Sizes)>> {
        let now = clock.elapsed();
        let age = |then: Duration| now.saturating_sub(then);
        let mut kept = std::mem::take(&mut self.early);
        kept.retain(|(then, _)| age(*then) <= *EARLY_SPAN.end());
        let mut newest = kept.pop_back();
        if newest
            .as_ref()
            .is_some_and(|(then, _)| age(*then) < *EARLY_SPAN.start())
            && !kept.is_empty()
        {
            newest = kept.pop_back();
        }
        let (then, base, wait) = match newest {
            Some((then, base)) => (then, base, EARLY_SPAN.start().saturating_sub(age(then))),
            None => (now, snapshot(groups), Duration::from_millis(PROBE_MS)),
        };
        if !wait.is_zero() {
            sleep(wait);
            *groups = census(k, scope, level.total)?;
        }
        let ms = clock.elapsed().saturating_sub(then).as_millis();
        let ms = u64::try_from(ms).unwrap_or(u64::MAX);
        let Snapshot {
            groups: base,
            sizes,
        } = base;
        let found = grown(groups, &base, share(level.fall, ms));
        let sizes = kept.pop_front().map_or(sizes, |(_, oldest)| oldest.sizes);
        Ok(found.map(|verdict| (verdict, sizes)))
    }

    /// The group to choose from. Without a result nobody is hit, and the reason has
    /// been reported already.
    fn target(
        &mut self,
        now: Duration,
        verdict: Verdict,
        before: Option<Sizes>,
        groups: &Census,
        scope: &Scope,
        level: &Level,
    ) -> Option<Target> {
        let (key, text) = match verdict {
            Verdict::Culprit(group) => {
                return Some(Target {
                    group,
                    guess: false,
                    before,
                    earlier: self.settled(now),
                })
            }
            Verdict::Largest(group) if self.budget.may_guess(now) => {
                return Some(Target {
                    group,
                    guess: true,
                    before: None,
                    earlier: None,
                })
            }
            Verdict::Largest(_) => (
                "\0".to_owned(),
                format!("No culprit in sight and already {MAX_ACTIONS} actions within a minute. sexy-oom is waiting."),
            ),
            Verdict::Blocked(name, bytes) => {
                let text = blocked_text(groups, &name, bytes, scope);
                (name, text)
            }
            Verdict::Nothing => (String::new(), nothing_text(scope)),
        };
        let used = used_percent(level.total, level.available);
        self.hold(now, &key, format!("{used}% RAM in use. {text}"));
        None
    }

    /// The line is reached and the pause since the last action is over.
    pub(super) fn engage(
        &mut self,
        k: &Kernel,
        scope: &Scope,
        clock: Instant,
        total: u64,
        urgent: bool,
    ) -> Result<bool> {
        let now = clock.elapsed();
        let mut groups = census(k, scope, total)?;
        let mut verdict = decide(
            &groups,
            self.history.front().map(|(_, look)| &look.groups),
            total,
            urgent,
        );
        // Measure again after counting: only the state of this moment decides.
        let (total, available) = ram(&read(&k.proc.join("meminfo"))?)?;
        if !high(total, available, self.kill_at) {
            return Ok(false);
        }
        let fall = self.trend.fall(clock.elapsed(), available);
        let level = Level {
            total,
            available,
            fall,
            fast: critical(total, available, self.kill_at)
                || fall.saturating_mul(GRACE.as_secs()) >= available,
            high: true,
            stalled: false,
            hanging: None,
        };
        let mut before = None;
        if level.fast && verdict != Verdict::Nothing {
            if let Some((found, sizes)) = self.racing(k, scope, &level, clock, &mut groups)? {
                before = matches!(found, Verdict::Culprit(_)).then_some(sizes);
                verdict = found;
            }
        }
        self.early.clear();
        let Some(target) = self.target(now, verdict, before, &groups, scope, &level) else {
            return Ok(false);
        };
        self.strike(k, scope, clock, &groups, target, &level)
    }
}
