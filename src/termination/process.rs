//! Read a process from /proc and decide whether it may be ended.

use super::protect::protected;
use super::scope::Scope;
use crate::read;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::{fs, io};

#[derive(Debug, Clone)]
pub(super) struct Info {
    /// Only set if all four user IDs are the same.
    pub(super) uid: Option<u32>,
    pub(super) name: String,
    /// What the process maps or has swapped out: `RssAnon` + `RssShmem` + `VmSwap`.
    /// File pages do not count, pages swapped out to zram do.
    pub(super) mem: u64,
    /// The part of it that other processes can map as well: `RssShmem`.
    pub(super) shared: u64,
}

pub(super) fn info(text: &str) -> Option<Info> {
    let field = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .map(str::trim)
    };
    let name = field("Name:")?;
    if name.is_empty() || name.chars().any(char::is_control) {
        return None;
    }
    if !matches!(
        field("State:")?.split_whitespace().next()?,
        "R" | "S" | "D" | "T" | "t"
    ) {
        return None;
    }
    let mut ids = field("Uid:")?.split_whitespace();
    let first = ids.next()?.parse::<u32>().ok()?;
    let mut same = true;
    for _ in 0..3 {
        same &= ids.next()?.parse::<u32>().ok()? == first;
    }
    if ids.next().is_some() {
        return None;
    }
    let bytes = |key: &str| {
        let mut values = field(key)?.split_whitespace();
        let n = values.next()?.parse::<u64>().ok()?.checked_mul(1024)?;
        (values.next()? == "kB").then_some(n)
    };
    // Kernel threads have no Vm lines. Before Linux 4.5 RssAnon is missing.
    let shared = bytes("RssShmem:").unwrap_or(0);
    let resident = match bytes("RssAnon:") {
        Some(anon) => anon.checked_add(shared)?,
        None => bytes("VmRSS:")?,
    };
    let mem = resident.checked_add(bytes("VmSwap:").unwrap_or(0))?;
    if mem == 0 {
        return None;
    }
    Some(Info {
        uid: same.then_some(first),
        name: name.into(),
        mem,
        shared: shared.min(mem),
    })
}

/// The cgroup v2 line from /proc/PID/cgroup. It is the name of the group.
pub(super) fn group_of(cgroups: &str) -> Option<&str> {
    cgroups.lines().find_map(|l| l.strip_prefix("0::"))
}

pub(super) fn leaf(group: &str) -> &str {
    group
        .rsplit('/')
        .find(|part| !part.is_empty())
        .unwrap_or(group)
}

/// A process as the census sees it. `pick` is only set if it may be ended.
pub(super) struct Look {
    pub(super) group: String,
    pub(super) details: Info,
    pub(super) pick: Option<(PathBuf, u32)>,
}

/// The path to an opened process directory. After PID reuse this descriptor cannot
/// point to a new process. The path goes through the /proc of this very process,
/// always the real one, whatever `Kernel` points to: the descriptor belongs here.
pub(super) fn opened(dir: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd()))
}

pub(super) fn look(dir: &File, scope: &Scope, min: u64) -> Option<Look> {
    // All checks use the same opened directory.
    let root = opened(dir);
    let cgroups = read(&root.join("cgroup")).ok()?;
    let group = group_of(&cgroups)?.to_owned();
    let details = info(&read(&root.join("status")).ok()?)?;
    let pick = (|| {
        if !scope.contains(&cgroups)
            || !details.uid.is_some_and(|uid| scope.allows(uid))
            || details.mem < min
            || protected(&details.name)
        {
            return None;
        }
        let adj = read(&root.join("oom_score_adj"))
            .ok()?
            .parse::<i32>()
            .ok()?;
        // A negative value means: spare this process.
        let adj = u32::try_from(adj).ok().filter(|adj| *adj <= 1000)?;
        let exe = match fs::read_link(root.join("exe")) {
            Ok(exe) => exe,
            Err(e) if scope.guess && e.kind() == io::ErrorKind::PermissionDenied => {
                return Some((PathBuf::new(), adj));
            }
            Err(_) => return None,
        };
        if protected(exe.file_name()?.to_str()?) {
            return None;
        }
        Some((exe, adj))
    })();
    Some(Look {
        group,
        details,
        pick,
    })
}
