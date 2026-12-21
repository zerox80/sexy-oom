//! Count all processes, summed up by group.

use super::limits::minimum;
use super::process::{leaf, look, Info};
use super::scope::Scope;
use crate::size;
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::{fs, io, process};

/// A candidate from the census, still without an opened process directory.
#[derive(Debug, Clone)]
pub(super) struct Entry {
    pub(super) pid: u32,
    pub(super) name: String,
    pub(super) mem: u64,
    pub(super) score: u128,
}

pub(super) struct Candidate {
    pub(super) pid: u32,
    pub(super) dir: File,
    pub(super) details: Info,
    exe: PathBuf,
    pub(super) group: String,
    score: u128,
}

/// The score the kernel also picks by: memory plus `oom_score_adj`.
fn score(mem: u64, adj: u32, total: u64) -> u128 {
    u128::from(mem) + u128::from(adj) * u128::from(total) / 1000
}

impl Candidate {
    /// Open a candidate from the census for the signal and check it again on the way.
    /// All further checks and both signals go through this one opened directory,
    /// so a reused process number can no longer be hit.
    pub(super) fn reopen(
        proc: &Path,
        entry: &Entry,
        group: &str,
        scope: &Scope,
        total: u64,
    ) -> Option<Self> {
        let dir = File::open(proc.join(entry.pid.to_string())).ok()?;
        let seen = look(&dir, scope, minimum(total))?;
        let (exe, adj) = seen.pick?;
        (seen.group == group && seen.details.name == entry.name).then(|| Self {
            pid: entry.pid,
            dir,
            score: score(seen.details.mem, adj, total),
            details: seen.details,
            exe,
            group: seen.group,
        })
    }

    pub(super) fn eligible(&self, scope: &Scope, min: u64) -> bool {
        look(&self.dir, scope, min).is_some_and(|now| {
            now.group == self.group
                && now.details.uid == self.details.uid
                && now.details.name == self.details.name
                && now.pick.is_some_and(|(exe, _)| exe == self.exe)
        })
    }
    pub(super) fn summary(&self) -> String {
        format!(
            "{} (PID {}, {} in {})",
            self.details.name,
            self.pid,
            size(self.details.mem),
            leaf(&self.group)
        )
    }
}

/// A group with everything that runs in it. Usually that is exactly one app.
#[derive(Default)]
pub(super) struct Group {
    /// Sum of the processes sexy-oom may end.
    pub(super) own: u64,
    /// Sum of all others: root, other users, protected programs, other groups.
    pub(super) other: u64,
    /// The largest of them, for a readable notice.
    pub(super) lead: Option<(u64, String)>,
    pub(super) best: Option<Candidate>,
    /// All processes in the group that sexy-oom may end.
    pub(super) picks: Vec<Entry>,
}

impl Group {
    pub(super) const fn all(&self) -> u64 {
        self.own.saturating_add(self.other)
    }
}

pub(super) type Census = HashMap<String, Group>;

pub(super) type Totals = HashMap<String, u64>;

/// Count all processes once and sort them by group. In a group the process wins
/// that the kernel would take first as well: memory plus `oom_score_adj`.
/// This way a browser ranks its own tabs ahead of the main process.
pub(super) fn census(proc: &Path, scope: &Scope, total: u64) -> io::Result<Census> {
    let mut groups = Census::new();
    for entry in fs::read_dir(proc)?.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|v| v.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(dir) = File::open(entry.path()) else {
            continue;
        };
        let Some(seen) = look(&dir, scope, minimum(total)) else {
            continue;
        };
        let group = groups.entry(seen.group.clone()).or_default();
        // PID 1 and the guard itself count too, but are never candidates.
        let Some((exe, adj)) = seen.pick.filter(|_| pid > 1 && pid != process::id()) else {
            group.other = group.other.saturating_add(seen.details.mem);
            if !group
                .lead
                .as_ref()
                .is_some_and(|(mem, _)| *mem >= seen.details.mem)
            {
                group.lead = Some((seen.details.mem, seen.details.name));
            }
            continue;
        };
        group.own = group.own.saturating_add(seen.details.mem);
        let weight = score(seen.details.mem, adj, total);
        group.picks.push(Entry {
            pid,
            name: seen.details.name.clone(),
            mem: seen.details.mem,
            score: weight,
        });
        if group.best.as_ref().is_some_and(|old| old.score >= weight) {
            continue;
        }
        group.best = Some(Candidate {
            pid,
            dir,
            details: seen.details,
            exe,
            group: seen.group,
            score: weight,
        });
    }
    Ok(groups)
}

pub(super) fn totals(groups: &Census) -> Totals {
    groups
        .iter()
        .map(|(name, group)| (name.clone(), group.all()))
        .collect()
}
