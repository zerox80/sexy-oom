//! The action against a hang: above the line, without RAM falling.

use super::rig::Rig;
use super::{app, Temp, KB};
use crate::control;
use crate::termination::watch::Watch;
use crate::GIB;
use std::time::{Duration, Instant};

/// The same watch, this many seconds later.
fn later(clock: Instant, secs: u64) -> Instant {
    clock.checked_sub(Duration::from_secs(secs)).unwrap()
}

/// Nothing went on for this many seconds.
const fn still(secs: u64) -> u64 {
    secs * 1_000_000
}

// The line is at 26214 kB available. All levels here are far above it.

#[test]
fn hang_ends_the_group_that_grew() {
    if control::uid().unwrap() == 0 {
        return;
    }
    let mut rig = Rig::new();
    let mut w = Watch::new(90);
    let clock = Instant::now();
    rig.start(1);
    rig.hang(0);
    assert!(!rig.tick(&mut w, clock, 100_000));
    rig.start(2);
    // Seven seconds are not enough: that can still be a program coming back from zram.
    rig.hang(still(7));
    assert!(!rig.tick(&mut w, later(clock, 7), 90_000));
    assert!(w.notice.is_none() && w.budget.unused());
    rig.hang(still(9));
    assert!(rig.tick(&mut w, later(clock, 9), 90_000));
    let text = w.notice.take().unwrap();
    assert!(
        text.starts_with("The computer was hanging, everything waited for memory. Ended: dd (PID "),
        "{text}"
    );
    std::thread::sleep(Duration::from_millis(50));
    // One process gives back enough to go on. More only follow if it goes on hanging.
    let gone = |rig: &mut Rig| rig.ended().iter().filter(|gone| **gone).count();
    assert_eq!(gone(&mut rig), 1);
    // The machine gets time to recover first.
    rig.hang(still(12));
    assert!(!rig.tick(&mut w, later(clock, 12), 90_000));
    rig.hang(still(18));
    assert!(!rig.tick(&mut w, later(clock, 18), 90_000));
    assert_eq!(gone(&mut rig), 1);
    // But it does not. The same group again: twice as many.
    rig.start(1);
    rig.hang(still(21));
    assert!(rig.tick(&mut w, later(clock, 21), 90_000));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(gone(&mut rig), 3);
}

#[test]
fn without_a_culprit_only_a_long_hang_ends_something() {
    if control::uid().unwrap() == 0 {
        return;
    }
    let mut rig = Rig::new();
    let mut w = Watch::new(90);
    let clock = Instant::now();
    rig.start(2);
    rig.hang(0);
    assert!(!rig.tick(&mut w, clock, 100_000));
    for secs in [5, 10, 14] {
        rig.hang(still(secs));
        assert!(!rig.tick(&mut w, later(clock, secs), 100_000), "{secs}");
    }
    assert!(w.notice.is_none() && w.budget.unused());
    assert_eq!(rig.ended(), [false, false]);
    rig.hang(still(16));
    assert!(rig.tick(&mut w, later(clock, 16), 100_000));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(rig.ended().iter().filter(|gone| **gone).count(), 1);
}

#[test]
fn waiting_that_is_not_for_ram_is_left_alone() {
    if control::uid().unwrap() == 0 {
        return;
    }
    let mut rig = Rig::new();
    let clock = Instant::now();
    rig.start(1);
    let mut roomy = Watch::new(90);
    let mut busy = Watch::new(90);
    rig.hang(0);
    assert!(!rig.tick(&mut roomy, clock, 200_000));
    assert!(!rig.tick(&mut busy, clock, 100_000));
    rig.start(2);
    rig.hang(still(20));
    // More than half of RAM is available.
    assert!(!rig.tick(&mut roomy, later(clock, 20), 140_000));
    // Some task was always waiting, but others got on with their work.
    rig.stall(still(20));
    assert!(!rig.tick(&mut busy, later(clock, 20), 90_000));
    for w in [roomy, busy] {
        assert!(w.notice.is_none() && w.budget.unused());
    }
    assert_eq!(rig.ended(), [false, false, false]);
}

#[test]
fn hang_nobody_can_end_is_reported_once() {
    let t = Temp::new();
    let build = "/test/app.slice/app-build.scope";
    t.item(37001, "cc1plus", 400_000, build, 250, 0);
    t.item(37002, "browser", 3_000_000, super::WEB, 1000, 0);
    let dir = t.0.join("pressure");
    std::fs::create_dir(&dir).unwrap();
    let tick = |w: &mut Watch, clock: Instant, secs: u64| {
        let us = still(secs);
        let text = format!("some avg10=0.00 total={us}\nfull avg10=0.00 total={us}");
        std::fs::write(dir.join("memory"), text).unwrap();
        let kb = 5_000_000;
        let info = format!("MemTotal: 16777216 kB\nMemAvailable: {kb} kB");
        std::fs::write(t.0.join("meminfo"), info).unwrap();
        w.tick(&t.kernel(), &app(), later(clock, secs), 16 * GIB, kb * KB)
            .unwrap()
    };
    let mut w = Watch::new(90);
    let clock = Instant::now();
    assert!(!tick(&mut w, clock, 0));
    // A build of another user grows. The large browser next to it does not pay for it.
    t.status(37001, "cc1plus", "VmRSS: 2400000 kB", 250);
    assert!(!tick(&mut w, clock, 9));
    let text = w.notice.take().unwrap();
    assert!(
        text.starts_with("Everything waits for memory at 71% RAM in use. Largest consumer cc1plus"),
        "{text}"
    );
    assert!(!tick(&mut w, clock, 11));
    assert!(!tick(&mut w, clock, 20));
    assert!(w.notice.is_none() && w.budget.unused());
}
