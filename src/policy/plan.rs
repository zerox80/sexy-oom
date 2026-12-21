//! Derive the next step from a measurement.

use super::buffer::percent;
use super::pace::step_limit;
use crate::metrics::{zram_ok, Psi, Sample};
use crate::{GIB, MIB};

#[derive(Debug, Clone, Copy)]
pub struct Plan {
    pub high: u64,
    pub reclaim: u64,
    pub state: &'static str,
    pub why: &'static str,
}

pub fn plan(s: &Sample, reserve: u8) -> Plan {
    let goal = percent(s.total, reserve);
    let room = s.avail.saturating_sub(goal);
    let floor = (s.total / 10).min(GIB);
    let busy = s.sys_psi.is_some_and(Psi::busy) || s.app_psi.is_some_and(Psi::busy);
    // The group may grow by the room that is left above the reserve. Page cache of the
    // group is part of its use and of available RAM at the same time, so the sum can
    // exceed all of RAM. A limit that high simply never takes hold.
    let budget = s.current.saturating_add(room).min(s.total);
    let mut high = budget.max(floor).max(s.current);
    if s.app_psi.is_some_and(Psi::busy) {
        high = high.max(s.current.saturating_add((s.total / 200).min(32 * MIB)));
    }
    // A multiple of 64 KiB is page-aligned on 4 KiB kernels too.
    high = high.saturating_add(65535) & !65535;
    let state = if busy || s.avail < percent(s.total, 5) {
        "high memory pressure"
    } else if s.avail < goal {
        "below the reserve"
    } else {
        "target reached"
    };
    let hold = |why| Plan {
        high,
        reclaim: 0,
        state,
        why,
    };
    // Use zram before the kill line already if it can help.
    // The soft limit itself still follows the configured reserve.
    let reclaim_goal = goal.max(percent(s.total, 12));
    if s.avail >= reclaim_goal {
        return hold("reserve reached");
    }
    let step = step_limit(s.total)
        .min(reclaim_goal - s.avail)
        .min(s.current.saturating_sub(floor) / 2);
    if step < MIB {
        return hold("small deviation or small group");
    }
    if busy || s.sys_psi.is_none() || s.app_psi.is_none() {
        return hold("PSI high or not available");
    }
    if let Err(why) = zram_ok(s.swaps.as_deref(), step) {
        return hold(why);
    }
    Plan {
        high,
        reclaim: step & !65535,
        state,
        why: "zram has room",
    }
}
