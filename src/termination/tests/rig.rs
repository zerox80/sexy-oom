//! A test rig with real processes: children started for the test in a rebuilt /proc.

use super::Temp;
use crate::control::Mode;
use crate::metrics::Kernel;
use crate::termination::process::info;
use crate::termination::scope::Scope;
use crate::termination::watch::Watch;
use crate::{control, read, MIB};
use std::fs;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::fs::symlink;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Imagined RAM of the test machine. The line of 90% is at 26214 kB available.
const TOTAL: u64 = 256 * MIB;

struct Hog(Child);

impl Drop for Hog {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// dd fills its buffer of 40 MiB and then hangs writing into a pipe nobody reads.
/// That way it holds the memory without doing anything.
fn hog() -> Hog {
    let child = Hog(Command::new("dd")
        .args(["if=/dev/zero", "bs=40M", "count=4"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap());
    let status = PathBuf::from(format!("/proc/{}/status", child.0.id()));
    for _ in 0..400 {
        if read(&status)
            .ok()
            .and_then(|text| info(&text))
            .is_some_and(|i| i.name == "dd" && i.mem >= 40 * MIB)
        {
            return child;
        }
        sleep(Duration::from_millis(5));
    }
    panic!("test process does not hold its memory")
}

pub(super) struct Rig {
    t: Temp,
    k: Kernel,
    scope: Scope,
    hogs: Vec<Hog>,
    handles: Vec<File>,
}

impl Rig {
    pub(super) fn new() -> Self {
        let t = Temp::new();
        let k = Kernel {
            proc: t.0.clone(),
            sys: t.0.join("sys"),
            run: t.0.join("run"),
        };
        let scope = Scope {
            mode: Mode::Private,
            owner: control::uid().unwrap(),
            relative: "/".into(),
            everything: false,
            guess: false,
        };
        Self {
            t,
            k,
            scope,
            hogs: Vec::new(),
            handles: Vec::new(),
        }
    }
    /// Only these children started for the test are in the rebuilt /proc.
    pub(super) fn start(&mut self, count: usize) {
        for _ in 0..count {
            let hog = hog();
            let handle = File::open(format!("/proc/{}", hog.0.id())).unwrap();
            symlink(
                format!("/proc/self/fd/{}", handle.as_raw_fd()),
                self.t.0.join(hog.0.id().to_string()),
            )
            .unwrap();
            self.hogs.push(hog);
            self.handles.push(handle);
        }
    }
    fn level(&self, kb: u64) -> u64 {
        // Rename instead of overwriting: the measurement never sees a half-written file.
        let new = self.t.0.join("meminfo.new");
        fs::write(&new, format!("MemTotal: 262144 kB\nMemAvailable: {kb} kB")).unwrap();
        fs::rename(new, self.t.0.join("meminfo")).unwrap();
        kb * 1024
    }
    /// The kernel's count of microseconds in which tasks had to wait for memory.
    pub(super) fn stall(&self, us: u64) {
        self.pressure(us, 0);
    }
    /// The same, and nothing else went on in the meantime.
    pub(super) fn hang(&self, us: u64) {
        self.pressure(us, us);
    }
    fn pressure(&self, some: u64, full: u64) {
        let dir = self.t.0.join("pressure");
        fs::create_dir_all(&dir).unwrap();
        let line = "avg10=0.00 avg60=0.00 avg300=0.00 total";
        fs::write(
            dir.join("memory"),
            format!("some {line}={some}\nfull {line}={full}\n"),
        )
        .unwrap();
    }
    pub(super) fn tick(&self, w: &mut Watch, clock: Instant, kb: u64) -> bool {
        let available = self.level(kb);
        w.tick(&self.k, &self.scope, clock, TOTAL, available)
            .unwrap()
    }
    /// Which children a SIGTERM has ended, in the order they were started.
    pub(super) fn ended(&mut self) -> Vec<bool> {
        let done = |hog: &mut Hog| {
            let status = hog.0.try_wait().unwrap();
            assert!(!status.is_some_and(|status| status.signal() != Some(15)));
            status.is_some()
        };
        self.hogs.iter_mut().map(done).collect()
    }
}
