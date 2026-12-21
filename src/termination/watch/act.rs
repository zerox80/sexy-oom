//! The end of every action: set its extent, send the signals, follow up.

use super::Watch;
use crate::metrics::{ram, Kernel};
use crate::policy::percent;
use crate::termination::census::{Candidate, Census};
use crate::termination::choice::{choose, Demand};
use crate::termination::limits::{
    line, margin, minimum, used_percent, AHEAD, AHEAD_FAST, HANG_RELIEF, MAX_VICTIMS, STREAK,
};
use crate::termination::scope::Scope;
use crate::termination::snapshot::Sizes;
use crate::termination::stall::{frozen_us, mostly};
use crate::termination::strike::{describe, follow, term};
use crate::{read, size, Result, MIB};
use std::time::{Duration, Instant};

/// The state at the moment of the action.
pub(super) struct Level {
    pub(super) total: u64,
    pub(super) available: u64,
    /// Bytes per second by which available RAM is falling.
    pub(super) fall: u64,
    /// At this pace the reserve does not even last until the grace period is over.
    pub(super) fast: bool,
    /// The kill line is reached. Otherwise this is an action before it.
    pub(super) high: bool,
    /// Before the line, and the reason is a stall. `fall` is the highest pace of
    /// the last seconds then.
    pub(super) stalled: bool,
    /// The machine has been hanging for this long. That is the reason for the action
    /// then, wherever available RAM is.
    pub(super) hanging: Option<Duration>,
}

/// Who is hit and how sure that is.
pub(super) struct Target {
    pub(super) group: String,
    /// No culprit in sight: the largest group is hit.
    pub(super) guess: bool,
    /// The group is growing at this moment and filling RAM this fast. These are
    /// the sizes its processes had a moment ago.
    pub(super) before: Option<Sizes>,
    /// For such a group also the sizes from the last regular look.
    pub(super) earlier: Option<Sizes>,
}

/// From this much growth within `ms` milliseconds a group counts as the cause of
/// the fast fall: a quarter of what RAM fell in that time is on that group, and at
/// least 32 MiB.
pub(super) fn share(fall: u64, ms: u64) -> u64 {
    ((fall / 1000).saturating_mul(ms) / 4).max(32 * MIB)
}

/// Several processes are named by count and size only. Their numbers follow here.
fn list(victims: &[Candidate]) {
    if victims.len() > 1 {
        let pids: Vec<String> = victims.iter().map(|p| p.pid.to_string()).collect();
        eprintln!("PIDs: {}", pids.join(" "));
    }
}

impl Watch {
    /// How much should become free and how many processes are hit at least.
    fn demand<'a>(&self, now: Duration, target: &'a Target, level: &Level) -> Demand<'a> {
        // Without a culprit exactly one process is hit.
        if target.guess {
            return Demand {
                need: 0,
                least: 1,
                before: None,
                earlier: None,
            };
        }
        let least = match &self.streak {
            Some((group, when, next))
                if *group == target.group && now.saturating_sub(*when) < STREAK =>
            {
                *next
            }
            _ => 1,
        };
        let short = line(level.total, self.kill_at).saturating_sub(level.available);
        let need = if target.before.is_some() {
            // Whatever is growing right now is ended, and with it the growth. Beyond
            // that only what is missing to get back below the line.
            if level.high {
                short.saturating_add(margin(level.total))
            } else {
                0
            }
        } else {
            let ahead = if level.fast { AHEAD_FAST } else { AHEAD };
            let need = short
                .saturating_add(margin(level.total))
                .saturating_add(level.fall.saturating_mul(ahead));
            // How much is missing in a hang cannot be read anywhere. If this was not
            // enough, the next action hits twice as many processes.
            let relief = level
                .hanging
                .map_or(0, |_| percent(level.total, HANG_RELIEF));
            need.max(relief)
        };
        // Where the kernel is holding processes back, and at the line, the last
        // regular look counts too. Before the line and without a stall the last
        // moments show every process of a hog, and nobody else is at risk.
        let wide = target.before.is_some() && (level.stalled || level.high);
        Demand {
            need,
            least,
            before: target.before.as_ref(),
            earlier: target.earlier.as_ref().filter(|_| wide),
        }
    }

    fn report(&mut self, victims: &[Candidate], level: &Level) {
        let speed = match (level.fast && level.fall > 0, level.stalled) {
            (true, true) => format!(", was falling by {}/s", size(level.fall)),
            (true, false) => format!(", falling by {}/s", size(level.fall)),
            (false, _) => String::new(),
        };
        let who = describe(victims);
        if let Some(lasted) = level.hanging {
            eprintln!(
                "Hanging for {} s at {}% RAM, {} available, everything waits for memory | SIGTERM to {who}",
                lasted.as_secs(),
                used_percent(level.total, level.available),
                size(level.available),
            );
            list(victims);
            self.notice = Some(format!(
                "The computer was hanging, everything waited for memory. Ended: {who}"
            ));
            return;
        }
        let (place, text) = if level.high {
            ("At", "Low on RAM")
        } else if level.stalled {
            ("Stalling before", "RAM is filling up very fast")
        } else {
            ("Just before", "RAM is filling up very fast")
        };
        let left = size(level.available);
        eprintln!(
            "{place} {}% RAM, {left} available{speed} | SIGTERM to {who}",
            self.kill_at
        );
        list(victims);
        self.notice = Some(format!("{text}. Ended: {who}"));
    }

    /// End the chosen processes of the target group and follow up on them.
    /// `true` if signals were sent.
    pub(super) fn strike(
        &mut self,
        k: &Kernel,
        scope: &Scope,
        clock: Instant,
        groups: &Census,
        target: Target,
        level: &Level,
    ) -> Result<bool> {
        let Some(group) = groups.get(&target.group) else {
            return Ok(false);
        };
        let demand = self.demand(clock.elapsed(), &target, level);
        let victims: Vec<Candidate> = choose(group, &demand)
            .into_iter()
            .filter_map(|entry| {
                Candidate::reopen(&k.proc, entry, (&target.group, group), scope, level.total)
            })
            .collect();
        let victims = term(victims)?;
        if victims.is_empty() {
            return Ok(false);
        }
        let at = clock.elapsed();
        if level.high {
            self.budget.sent(at, target.guess);
        } else {
            self.budget.lead(at, target.guess);
        }
        let next = victims.len().saturating_mul(2).min(MAX_VICTIMS);
        self.streak = (!target.guess).then_some((target.group, at, next));
        self.report(&victims, level);
        let measure = || ram(&read(&k.proc.join("meminfo"))?);
        // Whether everything has stood still since the signal as well.
        let frozen = || frozen_us(&read(&k.proc.join("pressure/memory")).ok()?);
        let before = level.hanging.and_then(|_| frozen());
        let hanging = || {
            let readings = before.zip(frozen());
            readings.is_some_and(|(old, new)| mostly(clock.elapsed().saturating_sub(at), old, new))
        };
        let min = minimum(level.total);
        follow(victims, scope, min, self.kill_at, measure, hanging);
        self.hang.reset();
        Ok(true)
    }
}
