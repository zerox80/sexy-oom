//! Whether the machine is stalling on memory right now.

use crate::termination::limits::HANG;
use crate::termination::stall::{frozen_us, stalled_us, Hang, Stall};
use std::time::Duration;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn reads_how_long_tasks_waited_for_memory() {
    let raw = "some avg10=1.32 avg60=0.88 avg300=0.22 total=89374913\n\
               full avg10=1.28 avg60=0.85 avg300=0.21 total=86236963\n";
    assert_eq!(stalled_us(raw), Some(89_374_913));
    assert_eq!(stalled_us("full avg10=0.00 total=5"), None);
    assert_eq!(stalled_us("some avg10=0.00 total=many"), None);
    assert_eq!(stalled_us(""), None);
    assert_eq!(frozen_us(raw), Some(86_236_963));
    assert_eq!(frozen_us("some avg10=0.00 total=5"), None);
}

#[test]
fn waiting_half_of_the_last_moments_is_a_stall() {
    let mut s = Stall::default();
    // Without an older reading nothing can be said.
    assert!(!s.choking(ms(0), 1_000_000));
    // A reading that is too fresh is no basis either.
    assert!(!s.choking(ms(100), 1_100_000));
    // Against the reading from 200 ms ago tasks waited 100 ms more: exactly half.
    assert!(s.choking(ms(200), 1_100_000));
    // The stall is over: nothing was added since then.
    assert!(!s.choking(ms(400), 1_100_000));
    // A little waiting is normal under load.
    assert!(!s.choking(ms(600), 1_170_000));
    // Readings older than a second are forgotten.
    assert!(!s.choking(ms(2000), 9_000_000));
    assert!(s.choking(ms(2200), 9_200_000));
}

/// Two readings per second from `from` to `to` milliseconds. In between everything
/// stood still for this share of the time in percent. Returns the last answer.
fn run(h: &mut Hang, frozen: &mut u64, from: u64, to: u64, share: u64) -> Option<Duration> {
    let mut last = None;
    for at in (from..=to).step_by(500).skip(1) {
        *frozen += 500 * 10 * share;
        last = h.lasting(ms(at), *frozen);
    }
    last
}

#[test]
fn standing_still_for_five_seconds_is_a_hang() {
    let (mut h, mut frozen) = (Hang::default(), 7_000_000);
    assert_eq!(h.lasting(ms(0), frozen), None);
    assert_eq!(run(&mut h, &mut frozen, 0, 4500, 100), None);
    assert_eq!(run(&mut h, &mut frozen, 4500, 5000, 100), Some(ms(5000)));
    // Exactly half of the time is still a hang, and the time goes on counting.
    assert_eq!(run(&mut h, &mut frozen, 5000, 16_000, 50), Some(ms(16_000)));
    // As soon as things move again, there is nothing to do.
    assert_eq!(run(&mut h, &mut frozen, 16_000, 17_000, 0), None);
    // Once it is over, a new hang counts from its own start.
    assert_eq!(run(&mut h, &mut frozen, 17_000, 30_000, 0), None);
    assert_eq!(run(&mut h, &mut frozen, 30_000, 34_000, 60), None);
    // 4.5 seconds of it are more than half of the last five.
    assert_eq!(run(&mut h, &mut frozen, 34_000, 34_500, 60), Some(ms(5000)));
    assert_eq!(run(&mut h, &mut frozen, 34_500, 38_000, 60), Some(ms(8500)));
}

#[test]
fn what_a_loaded_machine_does_is_no_hang() {
    let (mut h, mut frozen) = (Hang::default(), 0);
    h.lasting(ms(0), frozen);
    // Moving things to zram for a long time: a third of the time.
    assert_eq!(run(&mut h, &mut frozen, 0, 60_000, 34), None);
    assert_eq!(run(&mut h, &mut frozen, 60_000, 70_000, 5), None);
    // Fetching a large program back: nothing goes on for five whole seconds. That is
    // a hang, but it is over before anything is done against it.
    for at in (70_000..75_000).step_by(500) {
        let lasted = run(&mut h, &mut frozen, at, at + 500, 100);
        assert!(
            !lasted.is_some_and(|lasted| lasted >= HANG),
            "{at}: {lasted:?}"
        );
    }
    assert_eq!(run(&mut h, &mut frozen, 75_000, 76_000, 5), None);
    assert_eq!(run(&mut h, &mut frozen, 76_000, 90_000, 5), None);
}

#[test]
fn hang_starts_over_after_an_action_and_after_a_break() {
    let (mut h, mut frozen) = (Hang::default(), 0);
    h.lasting(ms(0), frozen);
    assert!(run(&mut h, &mut frozen, 0, 9000, 90).is_some());
    h.reset();
    assert_eq!(run(&mut h, &mut frozen, 9000, 14_000, 90), None);
    assert!(run(&mut h, &mut frozen, 14_000, 14_500, 90).is_some());
    // Nobody measured for ten minutes. What happened in between is not known, and
    // over that time a hang of a few seconds is nothing.
    assert_eq!(h.lasting(ms(614_500), frozen + 6_000_000), None);
}
