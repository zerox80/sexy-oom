//! Memory that several processes of a group map belongs to the group once.
//!
//! Every process shows all of a shared block as its own. After a fork parent and
//! child do the same with the pages neither of them has written to yet. Added up
//! process by process, a database or a browser looks several times as large as it is.

use super::process::Info;
use crate::read;
use std::path::{Component, Path};

/// What the processes of one group add up to while they are counted.
#[derive(Default)]
pub(super) struct Tally {
    /// Every process counted in full.
    sum: u64,
    /// The largest single process. The group holds at least that much.
    largest: u64,
    /// The shared part of every process added up, and the largest one of them.
    shared: u64,
    shared_top: u64,
}

impl Tally {
    pub(super) fn add(&mut self, process: &Info) {
        self.sum = self.sum.saturating_add(process.mem);
        self.largest = self.largest.max(process.mem);
        self.shared = self.shared.saturating_add(process.shared);
        self.shared_top = self.shared_top.max(process.shared);
    }

    pub(super) const fn sum(&self) -> u64 {
        self.sum
    }

    /// Counting every process in full can be too much by this at most.
    pub(super) const fn doubt(&self) -> u64 {
        self.sum.saturating_sub(self.largest)
    }

    /// What the group really holds. If the kernel keeps a count for the group, that
    /// one decides, between the largest process and the plain sum. Without it the
    /// shared part counts once instead of once per process.
    pub(super) fn real(&self, charged: Option<u64>) -> u64 {
        let twice = self.shared.saturating_sub(self.shared_top);
        let once = self.sum.saturating_sub(twice);
        charged.map_or(once, |charged| charged.clamp(self.largest, self.sum))
    }
}

/// What the kernel charges to a group, every page once: anonymous memory, shared
/// memory and swap. `None` if the group has no count of its own. The root group has
/// none either: its numbers are those of the whole machine.
pub(super) fn charged(root: &Path, group: &str) -> Option<u64> {
    let relative = Path::new(group.strip_prefix('/')?);
    let mut parts = relative.components();
    if relative.as_os_str().is_empty() || !parts.all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    let dir = root.join(relative);
    let stat = read(&dir.join("memory.stat")).ok()?;
    let bytes = |key: &str| {
        let value = |line: &str| {
            line.strip_prefix(key)?
                .strip_prefix(' ')?
                .parse::<u64>()
                .ok()
        };
        stat.lines().find_map(value)
    };
    // Without the count of swap the rest would be too little for whatever is swapped out.
    let swap = read(&dir.join("memory.swap.current")).ok()?;
    bytes("anon")?
        .checked_add(bytes("shmem")?)?
        .checked_add(swap.parse().ok()?)
}
