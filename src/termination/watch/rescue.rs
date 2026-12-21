//! The machine hangs although the line is not reached: end what causes it.
//!
//! Available RAM says how much the kernel could free, not what that costs. If the
//! programs in use need more than there is, every page it frees is needed again at
//! once. Then the machine stands still at 80% RAM in use too, and stays that way.

use super::act::{Level, Target};
use super::Watch;
use crate::metrics::{ram, Kernel};
use crate::termination::census::census;
use crate::termination::confined::confined;
use crate::termination::limits::{high, used_percent, HANG, HANG_LONG};
use crate::termination::scope::Scope;
use crate::termination::verdict::{blocked_text, decide, Verdict};
use crate::{read, Result};
use std::time::{Duration, Instant};

/// With half of RAM available, whatever is waiting there does not lack RAM.
const fn roomy(total: u64, available: u64) -> bool {
    available >= total / 2
}

impl Watch {
    /// Above the line everything has been standing still for `lasted`. The group that
    /// grew the most in the last minutes is hit. Without such a group sexy-oom waits
    /// for longer, and only then takes a process of the largest one.
    pub(super) fn rescue(
        &mut self,
        k: &Kernel,
        scope: &Scope,
        clock: Instant,
        lasted: Duration,
    ) -> Result<bool> {
        let now = clock.elapsed();
        if lasted < HANG || now < self.rescue_after || !self.budget.may_lead(now) {
            return Ok(false);
        }
        self.rescue_after = now + Duration::from_secs(1);
        let groups = census(k, scope, state(k)?.0)?;
        // Measure again after counting: only the state of this moment decides.
        let (total, available) = state(k)?;
        if roomy(total, available) || confined(k, &groups) {
            return Ok(false);
        }
        let long = lasted >= HANG_LONG;
        let base = self.history.front().map(|(_, look)| &look.groups);
        let (group, guess) = match decide(&groups, base, total, long) {
            Verdict::Culprit(group) => (group, false),
            Verdict::Largest(group) if long && self.budget.may_guess(now) => (group, true),
            Verdict::Blocked(name, bytes) => {
                let text = blocked_text(&groups, &name, bytes, scope);
                let used = used_percent(total, available);
                self.complain(
                    &name,
                    format!("Everything waits for memory at {used}% RAM in use. {text}"),
                );
                return Ok(false);
            }
            Verdict::Largest(_) | Verdict::Nothing => return Ok(false),
        };
        let level = Level {
            total,
            available,
            fall: self.fall,
            fast: false,
            high: high(total, available, self.kill_at),
            stalled: false,
            hanging: Some(lasted),
        };
        let target = Target {
            group,
            guess,
            before: None,
            earlier: None,
        };
        self.strike(k, scope, clock, &groups, target, &level)
    }
}

/// Total and available RAM at this moment.
fn state(k: &Kernel) -> Result<(u64, u64)> {
    ram(&read(&k.proc.join("meminfo"))?)
}
