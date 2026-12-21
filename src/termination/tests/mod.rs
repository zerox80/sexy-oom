//! Test scaffolding: a rebuilt /proc with freely chosen processes.

mod candidates;
mod choice;
mod confined;
mod decide;
mod early;
mod hang;
mod limits;
mod nuke;
mod rig;
mod scope;
mod services;
mod shared;
mod signals;
mod stall;
mod trend;

use crate::control::Mode;
use crate::metrics::Kernel;
use crate::termination::census::{census, Census};
use crate::termination::scope::Scope;
use crate::GIB;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::{fs, process};

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static ID: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "rw-terminate-{}-{}",
            process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn process(&self, pid: u32, name: &str, memory: &str, group: &str, uid: u32, adj: i32) {
        let path = self.0.join(pid.to_string());
        fs::create_dir(&path).unwrap();
        fs::write(path.join("cgroup"), format!("0::{group}")).unwrap();
        fs::write(path.join("oom_score_adj"), adj.to_string()).unwrap();
        self.status(pid, name, memory, uid);
        symlink(format!("/usr/bin/{name}"), path.join("exe")).unwrap();
    }
    /// Old kernel without `RssAnon`: `VmRSS` is the best approximation then.
    fn item(&self, pid: u32, name: &str, rss: u64, group: &str, uid: u32, adj: i32) {
        self.process(pid, name, &format!("VmRSS: {rss} kB"), group, uid, adj);
    }
    /// Write the status of a process anew, for one that grows between two censuses.
    fn status(&self, pid: u32, name: &str, memory: &str, uid: u32) {
        let status =
            format!("Name: {name}\nState: S (sleeping)\nUid: {uid} {uid} {uid} {uid}\n{memory}\n");
        fs::write(self.0.join(pid.to_string()).join("status"), status).unwrap();
    }
    /// /sys is in the same folder, and no group in it has a count of the kernel
    /// unless `charge` gave it one.
    fn kernel(&self) -> Kernel {
        Kernel {
            proc: self.0.clone(),
            sys: self.0.join("sys"),
            run: self.0.join("run"),
        }
    }
    fn census(&self) -> Census {
        census(&self.kernel(), &app(), 16 * GIB).unwrap()
    }
    /// What the kernel charges to a group, every page once, in kB.
    fn charge(&self, group: &str, anon: u64, shmem: u64, swap: u64) {
        let dir = self.kernel().root().join(group.trim_start_matches('/'));
        fs::create_dir_all(&dir).unwrap();
        let stat = format!(
            "anon {}\nfile 4096\nanon_thp 8192\nshmem {}\nshmem_thp 0\n",
            anon * KB,
            shmem * KB
        );
        fs::write(dir.join("memory.stat"), stat).unwrap();
        fs::write(dir.join("memory.swap.current"), format!("{}\n", swap * KB)).unwrap();
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn app() -> Scope {
    Scope {
        mode: Mode::Apps,
        relative: "/test/app.slice".into(),
        owner: 1000,
        everything: false,
        guess: false,
    }
}

const WORK: &str = "/test/app.slice/app-work.scope";

const WEB: &str = "/test/app.slice/app-web.scope";

const KB: u64 = 1024;
