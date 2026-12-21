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
    /// For such a group also the sizes from the last regular look, up to a minute
    /// ago. A process the kernel has been holding back shows its growth only there.
    pub(super) earlier: Option<&'a Sizes>,
}

/// How much a process has grown since then. A new one counts in full.
fn growth(entry: &Entry, before: Option<&Sizes>) -> u64 {
    before.map_or(0, |sizes| {
        let old = sizes.get(&entry.pid).copied().unwrap_or(0);
        entry.mem.saturating_sub(old)
    })
}

/// From this much growth since then a process is growing too: at least a quarter
/// as much as the strongest one.
fn peer(group: &Group, before: Option<&Sizes>) -> u64 {
    let top = group.picks.iter().map(|entry| growth(entry, before));
    (top.max().unwrap_or(0) / 4).max(1)
}

/// If the group is filling RAM very fast right now, all of its processes that are
/// growing are hit: a hog made of many processes only stops once all of them are
/// gone. A process counts as growing if it has grown in the last moments or since
/// the last regular look. What is merely large next to them, like the rest of a
/// browser, stays. Otherwise, and beyond that, the processes with the highest score
/// first, as many as it takes to cover the need.
pub(super) fn choose<'a>(group: &'a Group, demand: &Demand<'_>) -> Vec<&'a Entry> {
    let (now, since) = (peer(group, demand.before), peer(group, demand.earlier));
    let growing = |entry: &Entry| {
        growth(entry, demand.before) >= now || growth(entry, demand.earlier) >= since
    };
    let mut picks: Vec<(&Entry, bool)> = group
        .picks
        .iter()
        .map(|entry| (entry, growing(entry)))
        .collect();
    picks.sort_by_key(|(entry, grows)| (!*grows, Reverse(entry.score), entry.pid));
    let least = demand.least.max(1);
    let mut chosen = Vec::new();
    let mut covered = 0u64;
    for (entry, grows) in picks {
        if chosen.len() >= MAX_VICTIMS {
            break;
        }
        if grows || chosen.len() < least || covered < demand.need {
            chosen.push(entry);
            // What a process shares with the others does not become free with it.
            covered = covered.saturating_add(group.part(entry.mem));
        }
    }
    chosen
}
