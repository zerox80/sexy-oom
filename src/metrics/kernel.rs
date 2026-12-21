//! Access to /proc, /sys and /run, plus a measurement as a whole.

use super::memory::ram;
use super::psi::Psi;
use super::swap::{swaps, Swap};
use crate::{read, Result, GIB};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Sample {
    pub total: u64,
    pub avail: u64,
    pub current: u64,
    pub sys_psi: Option<Psi>,
    pub app_psi: Option<Psi>,
    pub swaps: Option<Vec<Swap>>,
}

impl Sample {
    pub fn example(pct: u64) -> Self {
        let calm = Some(Psi {
            some: 0.0,
            full: 0.0,
        });
        Self {
            total: 16 * GIB,
            avail: 16 * GIB * pct / 100,
            current: 12 * GIB,
            sys_psi: calm,
            app_psi: calm,
            swaps: Some(vec![Swap::example()]),
        }
    }
}

pub struct Kernel {
    pub proc: PathBuf,
    pub sys: PathBuf,
    /// The system service keeps its runtime data here.
    pub run: PathBuf,
}

impl Default for Kernel {
    fn default() -> Self {
        Self {
            proc: "/proc".into(),
            sys: "/sys".into(),
            run: "/run".into(),
        }
    }
}

impl Kernel {
    pub fn root(&self) -> PathBuf {
        self.sys.join("fs/cgroup")
    }
    /// systemd is the service manager of this machine.
    pub fn systemd(&self) -> bool {
        self.run.join("systemd/system").is_dir()
    }
    pub fn sample(&self, group: Option<&Path>) -> Result<Sample> {
        let (total, avail) = ram(&read(&self.proc.join("meminfo"))?)?;
        let psi = |p: PathBuf| read(&p).ok().and_then(|v| Psi::parse(&v));
        let current = match group {
            Some(g) => read(&g.join("memory.current"))?.parse()?,
            None => 0,
        };
        Ok(Sample {
            total,
            avail,
            current,
            sys_psi: psi(self.proc.join("pressure/memory")),
            app_psi: group.and_then(|g| psi(g.join("memory.pressure"))),
            swaps: read(&self.proc.join("swaps"))
                .ok()
                .and_then(|s| swaps(&s, &self.sys)),
        })
    }
    pub fn swap_room(&self, group: &Path, step: u64) -> bool {
        let root = self.root();
        if !group.starts_with(&root) || group == root {
            return false;
        }
        for g in group.ancestors() {
            if g == root {
                return true;
            }
            let Ok(cap) = read(&g.join("memory.swap.max")) else {
                return false;
            };
            if cap == "max" {
                continue;
            }
            let Ok(cap) = cap.parse::<u64>() else {
                return false;
            };
            let Some(used) = read(&g.join("memory.swap.current"))
                .ok()
                .and_then(|s| s.parse().ok())
            else {
                return false;
            };
            if cap.saturating_sub(used) < step {
                return false;
            }
        }
        false
    }
}
