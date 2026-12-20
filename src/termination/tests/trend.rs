//! The pace at which available RAM falls.

use crate::termination::trend::Trend;
use crate::GIB;
use std::time::Duration;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn fall_is_measured_against_the_oldest_usable_sample() {
    let mut t = Trend::default();
    assert_eq!(t.fall(ms(0), GIB), 0);
    t.push(ms(0), 10 * GIB);
    t.push(ms(500), 8 * GIB);
    assert_eq!(t.fall(ms(1000), 7 * GIB), 3 * GIB);
    // If RAM is rising, the pace is 0.
    assert_eq!(t.fall(ms(1000), 11 * GIB), 0);
}

#[test]
fn too_fresh_and_too_old_samples_do_not_count() {
    let mut t = Trend::default();
    t.push(ms(1000), 10 * GIB);
    assert_eq!(t.fall(ms(1050), GIB), 0);
    assert_eq!(t.fall(ms(1100), 9 * GIB), 10 * GIB);
    // After a pause without a measurement the pace is unknown, not huge.
    assert_eq!(t.fall(ms(9000), GIB), 0);
    t.push(ms(9000), 9 * GIB);
    assert_eq!(t.fall(ms(9500), 8 * GIB), 2 * GIB);
}

#[test]
fn recent_shows_a_fall_that_has_stopped() {
    let mut t = Trend::default();
    t.push(ms(0), 10 * GIB);
    t.push(ms(500), 8 * GIB);
    t.push(ms(900), 8 * GIB);
    // Over the whole second RAM fell, in the last 100 ms it did not.
    assert_eq!(t.fall(ms(1000), 8 * GIB), 2 * GIB);
    assert_eq!(t.recent(ms(1000), 8 * GIB), 0);
    // Still falling: one more GiB within those 100 ms.
    assert_eq!(t.recent(ms(1000), 7 * GIB), 10 * GIB);
    // A sample that is too fresh is skipped, the one before it counts.
    t.push(ms(960), 7 * GIB);
    assert_eq!(t.recent(ms(1000), 7 * GIB), 10 * GIB);
    assert_eq!(Trend::default().recent(ms(1000), GIB), 0);
}
