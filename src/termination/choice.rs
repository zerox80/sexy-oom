//! How many processes of a group one action hits.

use super::census::{Entry, Group};
use super::limits::MAX_VICTIMS;
use super::snapshot::Sizes;
use std::cmp::Reverse;

pub(super) struct Demand<'a> {
    /// This much should become free: the gap to the line plus the expected growth.
    pub(super) need: u64,
    /// At least this many are hit.
    pub(super) least: usize,
    /// Set when the group is filling RAM very fast right now: the sizes its processes
    /// had a moment ago. The comparison shows which of them are growing.
    pub(super) before: Option<&'a Sizes>,
}

/// How much a process has grown since a moment ago. A new one counts in full.
fn growth(entry: &Entry, before: Option<&Sizes>) -> u64 {
    before.map_or(0, |sizes| {
        let old = sizes.get(&entry.pid).copied().unwrap_or(0);
        entry.mem.saturating_sub(old)
    })
}

/// If the group is filling RAM very fast right now, all of its processes that are
/// growing at this moment are hit: a hog made of many processes only stops once all
/// of them are gone. What is merely large next to them, like the rest of a browser,
/// stays. Otherwise, and beyond that, the processes with the highest score first,
/// as many as it takes to cover the need.
pub(super) fn choose<'a>(group: &'a Group, demand: &Demand<'_>) -> Vec<&'a Entry> {
    let mut picks: Vec<(&Entry, u64)> = group
        .picks
        .iter()
        .map(|entry| (entry, growth(entry, demand.before)))
        .collect();
    // Whoever grows at least a quarter as much as the strongest one is growing too.
    let top = picks.iter().map(|(_, grown)| *grown).max().unwrap_or(0);
    let peer = (top / 4).max(1);
    picks.sort_by_key(|(entry, grown)| (*grown < peer, Reverse(entry.score), entry.pid));
    let least = demand.least.max(1);
    let mut chosen = Vec::new();
    let mut covered = 0u64;
    for (entry, grown) in picks {
        if chosen.len() >= MAX_VICTIMS {
            break;
        }
        if grown >= peer || chosen.len() < least || covered < demand.need {
            chosen.push(entry);
            covered = covered.saturating_add(entry.mem);
        }
    }
    chosen
}
