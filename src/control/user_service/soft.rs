//! The soft limit in the user service: keep it updated, pause on errors and
//! reclaim memory of the group.

use crate::control::reclaim::Reclaimer;
use crate::control::target::Target;
use crate::metrics::{Kernel, Sample};
use crate::policy::{Plan, Regulator};
use crate::Result;
use std::path::PathBuf;
use std::time::Instant;

pub(super) struct Soft {
    reg: Regulator,
    reclaimer: Reclaimer,
    reclaim: PathBuf,
    reserve: u8,
    kill_at: u8,
    /// After an error, try again only from this second on.
    retry: u64,
    /// The last reported error. The same one is not reported again.
    complaint: String,
}

impl Soft {
    pub(super) fn new(target: &Target, reserve: u8, kill_at: u8) -> Self {
        Self {
            reg: Regulator::default(),
            reclaimer: Reclaimer::default(),
            reclaim: target.path.join("memory.reclaim"),
            reserve,
            kill_at,
            retry: 0,
            complaint: String::new(),
        }
    }

    /// The limit set last.
    pub(super) const fn high(&self) -> Option<u64> {
        self.reg.last_high
    }

    /// Keep `MemoryHigh` updated. Before the first successful pass (`ready` is
    /// false) an error ends the service. After that only the soft limit pauses.
    pub(super) fn adjust(
        &mut self,
        target: &Target,
        now: u64,
        s: &Sample,
        p: &Plan,
        ready: bool,
    ) -> Result<()> {
        if now < self.retry {
            return Ok(());
        }
        let old = self.reg.last_high;
        let new = self.reg.limit(now, s, p, self.reserve);
        let failure = match target.adjust(old, new, self.reserve) {
            Ok(()) => {
                if !self.complaint.is_empty() && new.is_some() {
                    eprintln!("Soft limit active again");
                    self.complaint.clear();
                }
                return Ok(());
            }
            Err(e) if !ready => return Err(e),
            Err(e) => e,
        };
        // The soft limit is a convenience. Ending processes at the kill line keeps running.
        self.retry = now + 30;
        let actual = target.high().ok();
        // If the value did arrive and only the confirmation is missing, it counts.
        if new.is_none() || actual != new.map(|v| v.to_string()) {
            self.reg.revert(old);
            if old.is_some() && actual.as_deref() == Some("max") {
                // Someone removed the limit. Set it up again in the next pass.
                let _ = target.restore();
                self.reg = Regulator::default();
                self.retry = now;
            }
        }
        let text = failure.to_string();
        if text != self.complaint {
            eprintln!(
                "Soft limit paused, ending at {}% keeps running: {text}",
                self.kill_at
            );
            self.complaint = text;
        }
        Ok(())
    }

    /// Reclaim memory of the group if the plan says so and it is possible. Returns
    /// the reason for the status line.
    pub(super) fn reclaim(
        &mut self,
        k: &Kernel,
        target: &Target,
        now: u64,
        clock: Instant,
        s: &Sample,
        p: &Plan,
    ) -> &'static str {
        let mut eligible = p.reclaim > 0;
        let mut why = p.why;
        if eligible && (self.reclaimer.disabled || !self.reclaim.exists()) {
            eligible = false;
            why = "memory.reclaim not available";
        } else if eligible && !k.swap_room(&target.path, p.reclaim) {
            eligible = false;
            why = "cgroup swap limit reached or unknown";
        }
        if self.reg.due(now, s.avail, eligible) {
            let success = self.reclaimer.request(&self.reclaim, p.reclaim);
            self.reg
                .requested(clock.elapsed().as_secs(), s.avail, p.reclaim, success);
        }
        why
    }
}
