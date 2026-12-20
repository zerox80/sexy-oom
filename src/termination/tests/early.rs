//! The action just before the line: only for a group that provably fills RAM that fast.

use super::rig::Rig;
use super::{app, Temp, KB};
use crate::control;
use crate::metrics::Kernel;
use crate::termination::watch::Watch;
use crate::GIB;
use std::thread::sleep;
use std::time::{Duration, Instant};

fn pause() {
    sleep(Duration::from_millis(100));
}

#[test]
fn racing_group_is_ended_before_the_line() {
    if control::uid().unwrap() == 0 {
        return;
    }
    let mut rig = Rig::new();
    let mut w = Watch::new(90);
    let clock = Instant::now();
    rig.start(1);
    assert!(!rig.tick(&mut w, clock, 60000));
    pause();
    // RAM is falling fast towards the line: a census is taken ahead of time.
    assert!(!rig.tick(&mut w, clock, 45000));
    rig.start(1);
    pause();
    // Still above the line, but at this pace less than a second away from it, and
    // the comparison shows who is growing.
    assert!(rig.tick(&mut w, clock, 30000));
    let text = w.notice.take().unwrap();
    assert!(
        text.starts_with("RAM is filling up very fast. Ended: dd (PID "),
        "{text}"
    );
    sleep(Duration::from_millis(50));
    // Only the growing process is gone. The one next to it in the same group stays.
    assert_eq!(rig.ended(), [false, true]);
    // No second early action right away.
    rig.start(1);
    pause();
    assert!(!rig.tick(&mut w, clock, 27000));
    assert_eq!(rig.ended(), [false, true, false]);
}

#[test]
fn slow_fall_waits_for_the_line() {
    if control::uid().unwrap() == 0 {
        return;
    }
    let mut rig = Rig::new();
    let mut w = Watch::new(90);
    let clock = Instant::now();
    rig.start(1);
    assert!(!rig.tick(&mut w, clock, 30000));
    pause();
    assert!(!rig.tick(&mut w, clock, 29000));
    rig.start(1);
    pause();
    // The group has grown and the line is close, but at this pace the reserve
    // below the line lasts longer than a grace period.
    assert!(!rig.tick(&mut w, clock, 28000));
    assert!(w.notice.is_none() && w.budget.unused());
    assert_eq!(rig.ended(), [false, false]);
}

#[test]
fn fall_that_has_stopped_is_left_alone() {
    if control::uid().unwrap() == 0 {
        return;
    }
    let mut rig = Rig::new();
    let mut w = Watch::new(90);
    let clock = Instant::now();
    rig.start(1);
    assert!(!rig.tick(&mut w, clock, 60000));
    pause();
    assert!(!rig.tick(&mut w, clock, 40000));
    rig.start(1);
    pause();
    // The group has grown, but RAM is not falling any more: whatever was loading
    // is done and has stopped above the line.
    assert!(!rig.tick(&mut w, clock, 40000));
    assert!(w.notice.is_none() && w.budget.unused());
    assert_eq!(rig.ended(), [false, false]);
}

#[test]
fn stalling_machine_ends_the_racing_group_further_ahead() {
    if control::uid().unwrap() == 0 {
        return;
    }
    let mut rig = Rig::new();
    let mut w = Watch::new(90);
    let clock = Instant::now();
    rig.start(1);
    rig.stall(0);
    assert!(!rig.tick(&mut w, clock, 240_000));
    pause();
    // RAM is racing towards the line: a census is taken ahead of time.
    assert!(!rig.tick(&mut w, clock, 200_000));
    rig.start(2);
    pause();
    // Far above the line the fall has almost stopped. Whatever was loading may
    // simply be done, so nothing happens.
    assert!(!rig.tick(&mut w, clock, 199_000));
    pause();
    pause();
    // But the kernel reports that tasks have been waiting for memory ever since:
    // it cannot free memory as fast as the group takes it.
    rig.stall(10_000_000);
    assert!(rig.tick(&mut w, clock, 198_000));
    let text = w.notice.take().unwrap();
    assert!(
        text.starts_with("RAM is filling up very fast. Ended: 2 processes (dd, "),
        "{text}"
    );
    sleep(Duration::from_millis(50));
    assert_eq!(rig.ended(), [false, true, true]);
}

#[test]
fn stall_with_nothing_growing_ends_nothing() {
    if control::uid().unwrap() == 0 {
        return;
    }
    let mut rig = Rig::new();
    let mut w = Watch::new(90);
    let clock = Instant::now();
    rig.start(2);
    rig.stall(0);
    assert!(!rig.tick(&mut w, clock, 240_000));
    pause();
    assert!(!rig.tick(&mut w, clock, 200_000));
    pause();
    assert!(!rig.tick(&mut w, clock, 199_000));
    pause();
    pause();
    // The machine is stalling after a fast fall, but no group is growing.
    rig.stall(10_000_000);
    assert!(!rig.tick(&mut w, clock, 198_000));
    assert!(w.notice.is_none() && w.budget.unused());
    assert_eq!(rig.ended(), [false, false]);
}

#[test]
fn whoever_grew_in_the_last_seconds_goes_too() {
    if control::uid().unwrap() == 0 {
        return;
    }
    let mut rig = Rig::new();
    let mut w = Watch::new(90);
    let clock = Instant::now();
    rig.start(1);
    assert!(!rig.tick(&mut w, clock, 240_000));
    pause();
    // The first census, taken ahead of time.
    assert!(!rig.tick(&mut w, clock, 200_000));
    rig.start(1);
    sleep(Duration::from_millis(550));
    // The second one, still more than a second away from the line.
    assert!(!rig.tick(&mut w, clock, 180_000));
    rig.start(1);
    pause();
    // Now the line is less than a second away. Against the newest census only the
    // third process has grown, which shows that the group is still at it. Against
    // the oldest one the second has grown too: a hog whose processes take turns,
    // or one the kernel is slowing down, goes as a whole.
    assert!(rig.tick(&mut w, clock, 100_000));
    sleep(Duration::from_millis(50));
    assert_eq!(rig.ended(), [false, true, true]);
}

#[test]
fn nothing_growing_means_no_guess_before_the_line() {
    if control::uid().unwrap() == 0 {
        return;
    }
    let mut rig = Rig::new();
    let mut w = Watch::new(90);
    let clock = Instant::now();
    rig.start(2);
    assert!(!rig.tick(&mut w, clock, 60000));
    pause();
    assert!(!rig.tick(&mut w, clock, 45000));
    pause();
    // RAM is racing towards the line, but no group is growing.
    assert!(!rig.tick(&mut w, clock, 30000));
    assert!(w.notice.is_none() && w.budget.unused());
    assert_eq!(rig.ended(), [false, false]);
}

#[test]
fn group_that_may_not_be_ended_waits_for_the_line() {
    let t = Temp::new();
    let build = "/test/app.slice/app-build.scope";
    // A build owned by another user is growing fast. Next to it a large own app.
    t.item(36001, "cc1plus", 400_000, build, 250, 0);
    t.item(36002, "browser", 3_000_000, super::WEB, 1000, 0);
    let k = Kernel {
        proc: t.0.clone(),
        sys: t.0.join("sys"),
        run: t.0.join("run"),
    };
    let mut w = Watch::new(90);
    let clock = Instant::now();
    let tick = |w: &mut Watch, kb: u64| w.tick(&k, &app(), clock, 16 * GIB, kb * KB).unwrap();
    assert!(!tick(&mut w, 4_000_000));
    pause();
    assert!(!tick(&mut w, 3_000_000));
    t.status(36001, "cc1plus", "VmRSS: 2400000 kB", 250);
    pause();
    // Nobody is hit in its place, and nothing is reported before the line.
    assert!(!tick(&mut w, 2_000_000));
    assert!(w.notice.is_none() && w.budget.unused());
}
