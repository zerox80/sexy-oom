//! Count all processes, summed up by group.

use super::limits::minimum;
use super::process::{leaf, look, Info};
use super::scope::Scope;
use super::shared::{charged, Tally};
use crate::metrics::Kernel;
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
    /// Its share of what the group really holds. Less than its own size if it maps
    /// memory together with others of the group.
    pub(super) part: u64,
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
        (name, group): (&str, &Group),
        scope: &Scope,
        total: u64,
    ) -> Option<Self> {
        let dir = File::open(proc.join(entry.pid.to_string())).ok()?;
        let seen = look(&dir, scope, minimum(total))?;
        let (exe, adj) = seen.pick?;
        (seen.group == name && seen.details.name == entry.name).then(|| Self {
            pid: entry.pid,
            dir,
            score: score(seen.details.mem, adj, total),
            part: group.part(seen.details.mem),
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
    /// What the processes sexy-oom may end hold together.
    pub(super) own: u64,
    /// The same for all others: root, other users, protected programs, other groups.
    pub(super) other: u64,
    /// The largest of them, for a readable notice.
    pub(super) lead: Option<(u64, String)>,
    pub(super) best: Option<Candidate>,
    /// All processes in the group that sexy-oom may end.
    pub(super) picks: Vec<Entry>,
    /// Every process of the group counted in full.
    tally: Tally,
}

fn scaled(value: u64, real: u64, sum: u64) -> u64 {
    let part = u128::from(value) * u128::from(real) / u128::from(sum.max(1));
    u64::try_from(part).unwrap_or(u64::MAX)
}

impl Group {
    pub(super) const fn all(&self) -> u64 {
        self.own.saturating_add(self.other)
    }

    /// The share of a process of this size in what the group really holds.
    pub(super) fn part(&self, mem: u64) -> u64 {
        scaled(mem, self.all(), self.tally.sum()).min(mem)
    }

    /// Up to here every process counted in full. Memory that several of them map
    /// was counted several times that way. Bring both sums down to what the group
    /// really holds. A group where that cannot change much is left as it is.
    fn settle(&mut self, root: &Path, name: &str, floor: u64) {
        if self.tally.doubt() < floor {
            return;
        }
        let (real, sum) = (self.tally.real(charged(root, name)), self.all());
        if real >= sum {
            return;
        }
        self.own = scaled(self.own, real, sum);
        self.other = real.saturating_sub(self.own);
        let part = self.best.as_ref().map(|p| self.part(p.details.mem));
        if let (Some(best), Some(part)) = (&mut self.best, part) {
            best.part = part;
        }
    }
}

pub(super) type Census = HashMap<String, Group>;

pub(super) type Totals = HashMap<String, u64>;

/// Count all processes once and sort them by group. In a group the process wins
/// that the kernel would take first as well: memory plus `oom_score_adj`.
/// This way a browser ranks its own tabs ahead of the main process.
/// Memory that several processes of a group map counts once for the group.
pub(super) fn census(k: &Kernel, scope: &Scope, total: u64) -> io::Result<Census> {
    let mut groups = Census::new();
    for entry in fs::read_dir(&k.proc)?.flatten() {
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
        group.tally.add(&seen.details);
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
            part: seen.details.mem,
            details: seen.details,
            exe,
            group: seen.group,
            score: weight,
        });
    }
    let root = k.root();
    for (name, group) in &mut groups {
        group.settle(&root, name, minimum(total));
    }
    Ok(groups)
}

pub(super) fn totals(groups: &Census) -> Totals {
    groups
        .iter()
        .map(|(name, group)| (name.clone(), group.all()))
        .collect()
}
