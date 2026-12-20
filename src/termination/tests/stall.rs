//! Whether the machine is stalling on memory right now.

use crate::termination::stall::{stalled_us, Stall};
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
