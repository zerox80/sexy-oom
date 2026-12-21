//! Track the soft limit over time.

use super::buffer::percent;
use super::plan::Plan;
use crate::metrics::{Psi, Sample};
use crate::MIB;

#[derive(Default)]
pub struct Regulator {
    pub last_high: Option<u64>,
    changed: u64,
    /// Value of the limit since the reserve was undershot.
    anchor: Option<u64>,
    low_since: Option<u64>,
    next: u64,
    response: Option<(u64, u64)>,
    misses: u8,
}

impl Regulator {
    /// The last change did not arrive. Start from the old value again on the next try.
    pub fn revert(&mut self, old: Option<u64>) {
        self.last_high = old;
    }
    pub fn limit(&mut self, now: u64, s: &Sample, p: &Plan, reserve: u8) -> Option<u64> {
        let mut new = p.high;
        if let Some(old) = self.last_high {
            let short = s.avail < percent(s.total, reserve);
            if short {
                // Below the reserve the group does not grow any further. The limit does not
                // follow it down either: if the kernel swaps the apps out because something
                // else fills RAM, they should be allowed to take their memory back.
                new = *self.anchor.get_or_insert_with(|| new.min(old));
                if s.app_psi.is_some_and(Psi::busy) {
                    // If the group stalls at its limit, it gets some room once. The kernel
                    // rounds to whole pages. Any other value would come back changed and
                    // look like one that somebody else has set.
                    new = new.saturating_add((s.total / 200).min(32 * MIB)) & !65535;
                }
            } else {
                self.anchor = None;
            }
            let relief = short && new > old;
            // Opening is quick, tightening is done with care.
            let wait = if !short && new > old { 1 } else { 3 };
            if now.saturating_sub(self.changed) < wait
                || (!relief && new.abs_diff(old) < (s.total / 200).max(4 * MIB))
            {
                return None;
            }
        }
        self.changed = now;
        self.last_high = Some(new);
        Some(new)
    }
    pub fn due(&mut self, now: u64, avail: u64, eligible: bool) -> bool {
        if now >= self.next {
            if let Some((before, bytes)) = self.response.take() {
                self.misses = if avail < before.saturating_add(bytes / 8) {
                    self.misses + 1
                } else {
                    0
                };
                if self.misses >= 3 {
                    self.next = now + 30;
                    self.misses = 0;
                }
            }
        }
        if !eligible {
            self.low_since = None;
            return false;
        }
        now.saturating_sub(*self.low_since.get_or_insert(now)) >= 2 && now >= self.next
    }
    pub fn requested(&mut self, now: u64, avail: u64, bytes: u64, ok: bool) {
        self.next = now + if ok { 2 } else { 30 };
        self.response = ok.then_some((avail, bytes));
    }
}
