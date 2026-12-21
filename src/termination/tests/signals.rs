//! Real signals to specially started test processes.

use super::{app, Temp, KB, WEB};
use crate::control::Mode;
use crate::metrics::Kernel;
use crate::termination::limits::{minimum, GRACE};
use crate::termination::process::info;
use crate::termination::scope::Scope;
use crate::termination::syscall::{check_support, pin_memory, signal, Signal};
use crate::termination::watch::Watch;
use crate::{control, read, GIB, MIB};
use std::fs;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::os::fd::AsRawFd;
use std::os::unix::fs::symlink;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

#[test]
fn descriptor_supported() {
    check_support().unwrap();
}

#[test]
fn memory_can_be_pinned_or_fails_cleanly() {
    // With a tight RLIMIT_MEMLOCK the call may fail, but never crash.
    let _ = pin_memory();
}

// There is exactly one started child process in this test directory.
// The real process list is never searched for a signal target.
struct Sleeper(Child);

impl Drop for Sleeper {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

// 1 MiB of imagined RAM: so even a tiny test process counts as big enough.
const SMALL: u64 = MIB;

fn sleeper(ignore: bool) -> Sleeper {
    let script = if ignore {
        "trap '' TERM; echo ok; exec /bin/sleep 15"
    } else {
        "echo ok; exec /bin/sleep 15"
    };
    let mut child = Sleeper(
        Command::new("/bin/sh")
            .args(["-c", script])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut ready = String::new();
    BufReader::new(child.0.stdout.take().unwrap())
        .read_line(&mut ready)
        .unwrap();
    assert_eq!(ready, "ok\n");
    // The name "sleep" becomes visible during exec already, before the
    // dynamic linker is done and the memory can be measured reliably.
    let status = PathBuf::from(format!("/proc/{}/status", child.0.id()));
    for _ in 0..200 {
        if let Ok(text) = read(&status) {
            if text
                .lines()
                .any(|s| s.starts_with("State:") && s[6..].trim_start().starts_with('S'))
                && info(&text).is_some_and(|i| i.name == "sleep" && i.mem >= minimum(SMALL))
            {
                return child;
            }
        }
        sleep(Duration::from_millis(5));
    }
    panic!("Test child could not start completely")
}

/// Rename instead of overwrite: the measurement never sees a half-written file.
fn level(dir: &Path, kb: u64) {
    let new = dir.join("meminfo.new");
    fs::write(&new, format!("MemTotal: 1024 kB\nMemAvailable: {kb} kB")).unwrap();
    fs::rename(new, dir.join("meminfo")).unwrap();
}

/// `after` is the level the measurement shows half a second after SIGTERM.
fn exercise(ignore: bool, after: Option<u64>) -> (Option<i32>, Duration) {
    let mut child = sleeper(ignore);
    let path = PathBuf::from(format!("/proc/{}", child.0.id()));
    let handle = File::open(&path).unwrap();
    let t = Temp::new();
    symlink(
        format!("/proc/self/fd/{}", handle.as_raw_fd()),
        t.0.join(child.0.id().to_string()),
    )
    .unwrap();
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
    let mut w = Watch::new(90);
    let now = Instant::now();
    level(&t.0, 103);
    assert!(!w.tick(&k, &scope, now, SMALL, 103 * KB).unwrap());
    assert!(!w.tick(&k, &scope, now, SMALL, 102 * KB).unwrap()); // second reading already better
    assert!(child.0.try_wait().unwrap().is_none());
    level(&t.0, 102);
    let dir = t.0.clone();
    let change = after.map(|kb| {
        std::thread::spawn(move || {
            sleep(Duration::from_millis(500));
            level(&dir, kb);
        })
    });
    let start = Instant::now();
    let mut w = Watch::new(90);
    let sent = w.tick(&k, &scope, now, SMALL, 102 * KB).unwrap();
    let took = start.elapsed();
    assert!(sent);
    assert!(w.notice.take().unwrap().contains("sleep"));
    if let Some(thread) = change {
        thread.join().unwrap();
    }
    if after.is_some_and(|kb| kb > 102) {
        assert!(child.0.try_wait().unwrap().is_none());
        return (None, took);
    }
    let status = child.0.wait().unwrap();
    assert!(signal(&handle, Signal::Check).is_err());
    (status.signal(), took)
}

#[test]
fn real_sigterm_to_test_child() {
    if control::uid().unwrap() != 0 {
        let (sig, took) = exercise(false, None);
        assert_eq!(sig, Some(15));
        assert!(took < GRACE);
    }
}

#[test]
fn escalation_only_to_ignoring_child() {
    if control::uid().unwrap() != 0 {
        let (sig, took) = exercise(true, None);
        assert_eq!(sig, Some(9));
        assert!(took >= GRACE);
    }
}

#[test]
fn no_escalation_when_ram_recovers() {
    if control::uid().unwrap() != 0 {
        assert_eq!(exercise(true, Some(205)).0, None);
    }
}

#[test]
fn immediate_escalation_when_ram_turns_critical() {
    if control::uid().unwrap() != 0 {
        // 51 kB of 1024 kB is less than half the reserve.
        let (sig, took) = exercise(true, Some(51));
        assert_eq!(sig, Some(9));
        assert!(took < GRACE, "SIGKILL only came after {took:?}");
    }
}

/// Far above the line, but everything stands still. `after` seconds later things
/// move again.
fn hanging(after: u64) -> Option<i32> {
    let mut child = sleeper(true);
    let handle = File::open(format!("/proc/{}", child.0.id())).unwrap();
    let t = Temp::new();
    let link = format!("/proc/self/fd/{}", handle.as_raw_fd());
    symlink(link, t.0.join(child.0.id().to_string())).unwrap();
    fs::create_dir(t.0.join("pressure")).unwrap();
    let frozen = |dir: &Path, ms: u128| {
        let new = dir.join("pressure/new");
        let us = ms * 1000;
        fs::write(&new, format!("some total={us}\nfull total={us}")).unwrap();
        fs::rename(new, dir.join("pressure/memory")).unwrap();
    };
    let scope = Scope {
        mode: Mode::Private,
        owner: control::uid().unwrap(),
        relative: "/".into(),
        everything: false,
        guess: false,
    };
    let mut w = Watch::new(90);
    let start = Instant::now();
    let clock = |secs| start.checked_sub(Duration::from_secs(secs)).unwrap();
    level(&t.0, 400);
    frozen(&t.0, 0);
    let mut tick = |secs| w.tick(&t.kernel(), &scope, clock(secs), SMALL, 400 * KB);
    assert!(!tick(0).unwrap());
    frozen(&t.0, 16_000);
    let dir = t.0.clone();
    let moves = std::thread::spawn(move || {
        let begin = Instant::now();
        while begin.elapsed() < Duration::from_secs(after) {
            sleep(Duration::from_millis(20));
            frozen(&dir, 16_000 + begin.elapsed().as_millis());
        }
    });
    assert!(tick(16).unwrap());
    moves.join().unwrap();
    let status = child.0.try_wait().unwrap();
    status.and_then(|status| status.signal())
}

#[test]
fn hang_that_outlasts_the_grace_period_ends_with_sigkill() {
    if control::uid().unwrap() != 0 {
        assert_eq!(hanging(4), Some(9));
    }
}

#[test]
fn no_escalation_when_the_hang_is_over() {
    if control::uid().unwrap() != 0 {
        assert_eq!(hanging(0), None);
    }
}

#[test]
fn held_fire_is_reported_once() {
    let t = Temp::new();
    t.item(26001, "browser", 300_000, WEB, 1000, 0);
    t.item(
        26002,
        "database",
        900_000,
        "/system.slice/db.service",
        999,
        0,
    );
    fs::write(
        t.0.join("meminfo"),
        "MemTotal: 16777216 kB\nMemAvailable: 1000000 kB",
    )
    .unwrap();
    let k = Kernel {
        proc: t.0.clone(),
        sys: t.0.join("sys"),
        run: t.0.join("run"),
    };
    let mut w = Watch::new(90);
    let clock = Instant::now();
    assert!(!w.tick(&k, &app(), clock, 16 * GIB, 1_000_000 * KB).unwrap());
    let text = w.notice.take().unwrap();
    assert!(text.contains("database in db.service"), "{text}");
    assert!(text.contains("Your own apps are spared"));
    // Same situation, no second notice and no signal.
    assert!(!w.tick(&k, &app(), clock, 16 * GIB, 1_000_000 * KB).unwrap());
    assert!(w.notice.is_none());
    assert!(w.budget.unused());
}
