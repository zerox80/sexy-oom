//! Whether the waiting for memory comes from a limit that a group has of its own.
//!
//! A container with 500 MiB that needs 600 waits all the time, no matter how much RAM
//! the machine has left. If nothing else has anything to do at that moment, the kernel
//! reports that the whole machine stands still, although nobody else notices.

use super::census::Census;
use crate::control::Mode;
use crate::metrics::{Kernel, Psi};
use crate::read;
use std::collections::HashSet;
use std::path::Path;

/// The group has a limit of its own and is at it: 90% of it are in use.
fn limited(dir: &Path) -> bool {
    let number = |file: &str| read(&dir.join(file)).ok()?.parse::<u64>().ok();
    let limits = [number("memory.high"), number("memory.max")];
    let Some(limit) = limits.into_iter().flatten().min() else {
        return false;
    };
    number("memory.current").is_some_and(|used| used >= limit / 10 * 9)
}

/// The share of the last ten seconds in which everything there stood still.
fn frozen(file: &Path) -> Option<f64> {
    read(file)
        .ok()
        .and_then(|raw| Psi::parse(&raw))
        .map(|psi| psi.full)
}

/// A group at a limit of its own accounts for at least half of the standstill. The
/// soft limit of sexy-oom does not count: that one follows the RAM of the machine.
pub(super) fn confined(k: &Kernel, groups: &Census) -> bool {
    let Some(whole) = frozen(&k.proc.join("pressure/memory")) else {
        return false;
    };
    let root = k.root();
    let mut seen = HashSet::new();
    for name in groups.keys() {
        // The limit can also be on a group further up, like the one of all containers.
        for part in Path::new(name.trim_start_matches('/')).ancestors() {
            if part.as_os_str().is_empty() || !seen.insert(part) {
                break;
            }
            let own = part.file_name().and_then(|leaf| leaf.to_str());
            if own.is_some_and(|leaf| Mode::parse(leaf).is_ok()) {
                continue;
            }
            let dir = root.join(part);
            if limited(&dir)
                && frozen(&dir.join("memory.pressure")).is_some_and(|there| there * 2.0 >= whole)
            {
                return true;
            }
        }
    }
    false
}
