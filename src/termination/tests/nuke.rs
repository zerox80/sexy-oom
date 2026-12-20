//! A hog made of several processes. Real signals to test processes started for this.

use super::rig::Rig;
use crate::control;
use crate::termination::watch::Watch;
use std::thread::sleep;
use std::time::{Duration, Instant};

#[test]
fn fast_nuke_is_ended_in_one_action() {
    if control::uid().unwrap() == 0 {
        return;
    }
    let mut rig = Rig::new();
    let mut w = Watch::new(90);
    let clock = Instant::now();
    // Before the hog: the history does not know its group yet.
    assert!(!rig.tick(&mut w, clock, 200_000));
    rig.start(3);
    assert!(!rig.tick(&mut w, clock, 200_000));
    sleep(Duration::from_millis(120));
    // From 195 MiB to 25 MiB in a good 100 ms: the reserve will not last two seconds.
    assert!(rig.tick(&mut w, clock, 26000));
    let text = w.notice.take().unwrap();
    assert!(
        text.contains("Low on RAM. Ended: 3 processes (dd, "),
        "{text}"
    );
    sleep(Duration::from_millis(50));
    assert_eq!(rig.ended(), [true, true, true]);
}

#[test]
fn slow_growth_ends_one_then_twice_as_many() {
    if control::uid().unwrap() == 0 {
        return;
    }
    let mut rig = Rig::new();
    let mut w = Watch::new(90);
    let clock = Instant::now();
    assert!(!rig.tick(&mut w, clock, 200_000));
    rig.start(3);
    // Two seconds later RAM is just above the line and hardly falling any more.
    let later = clock.checked_sub(Duration::from_secs(2)).unwrap();
    assert!(!rig.tick(&mut w, later, 26300));
    assert!(rig.tick(&mut w, later, 26100));
    assert!(w.notice.take().unwrap().contains("dd (PID "));
    sleep(Duration::from_millis(50));
    let ended = |rig: &mut Rig| rig.ended().into_iter().filter(|gone| *gone).count();
    assert_eq!(ended(&mut rig), 1);
    // Nothing happens before the pause is over.
    assert!(!rig.tick(
        &mut w,
        later.checked_sub(Duration::from_secs(1)).unwrap(),
        26100
    ));
    assert_eq!(ended(&mut rig), 1);
    // The same group is at the line again right away: now twice as many are hit.
    assert!(rig.tick(
        &mut w,
        later.checked_sub(Duration::from_secs(4)).unwrap(),
        26100
    ));
    let text = w.notice.take().unwrap();
    assert!(text.contains("2 processes (dd, "), "{text}");
    sleep(Duration::from_millis(50));
    assert_eq!(ended(&mut rig), 3);
}

#[test]
fn only_what_grows_right_now_is_ended_at_the_line() {
    if control::uid().unwrap() == 0 {
        return;
    }
    let mut rig = Rig::new();
    let mut w = Watch::new(90);
    let clock = Instant::now();
    // The group has been around for a while. In the history its growth does not stand out.
    rig.start(2);
    assert!(!rig.tick(&mut w, clock, 60000));
    sleep(Duration::from_millis(100));
    // RAM is falling towards the line: now a census is taken ahead of time.
    assert!(!rig.tick(&mut w, clock, 40000));
    rig.start(1);
    sleep(Duration::from_millis(100));
    // At the line the comparison shows which process of the group is growing.
    assert!(rig.tick(&mut w, clock, 26000));
    let text = w.notice.take().unwrap();
    assert!(text.starts_with("Low on RAM. Ended: dd (PID "), "{text}");
    sleep(Duration::from_millis(50));
    assert_eq!(rig.ended(), [false, false, true]);
}

#[test]
fn without_a_visible_culprit_only_one_is_ended() {
    if control::uid().unwrap() == 0 {
        return;
    }
    let mut rig = Rig::new();
    let mut w = Watch::new(90);
    let clock = Instant::now();
    rig.start(3);
    assert!(!rig.tick(&mut w, clock, 60000));
    sleep(Duration::from_millis(100));
    // RAM is falling fast, but no group is growing: neither in the history nor now.
    assert!(rig.tick(&mut w, clock, 26000));
    assert!(w.notice.take().unwrap().contains("dd (PID "));
    sleep(Duration::from_millis(50));
    assert_eq!(rig.ended().into_iter().filter(|gone| *gone).count(), 1);
}
