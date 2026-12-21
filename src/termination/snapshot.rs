//! What is kept from a census for a later comparison.

use super::census::{totals, Census, Totals};
use std::collections::HashMap;

/// The memory of every process sexy-oom may end.
pub(super) type Sizes = HashMap<u32, u64>;

pub(super) struct Snapshot {
    pub(super) groups: Totals,
    pub(super) sizes: Sizes,
}

pub(super) fn snapshot(groups: &Census) -> Snapshot {
    Snapshot {
        groups: totals(groups),
        sizes: groups
            .values()
            .flat_map(|group| &group.picks)
            .map(|entry| (entry.pid, entry.mem))
            .collect(),
    }
}
