//! Which regular look a comparison goes back to.

use super::Watch;
use crate::termination::census::Totals;
use crate::termination::snapshot::{Sizes, Snapshot};
use std::time::Duration;

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// A watch that took a regular look at each of these moments. The look at second
/// `n` knows exactly one process, the one with PID `n`.
fn watch(looks: &[u32]) -> Watch {
    let mut w = Watch::new(90);
    for &at in looks {
        let look = Snapshot {
            groups: Totals::default(),
            sizes: Sizes::from([(at, 1)]),
        };
        w.history.push_back((secs(u64::from(at)), look));
    }
    w
}

/// The look a comparison at this moment goes back to, named by its second.
fn chosen(w: &Watch, now: u64) -> Option<u32> {
    w.settled(secs(now))
        .and_then(|sizes| sizes.keys().next().copied())
}

#[test]
fn the_newest_look_that_is_old_enough_counts() {
    let w = watch(&[0, 30, 58]);
    // The look of two seconds ago may already lie inside the jerks of a hog.
    assert_eq!(chosen(&w, 60), Some(30));
    assert_eq!(chosen(&w, 63), Some(58));
    // Exactly five seconds and exactly a minute still count.
    assert_eq!(chosen(&w, 35), Some(30));
    assert_eq!(chosen(&watch(&[0]), 60), Some(0));
}

#[test]
fn right_after_the_start_the_first_look_has_to_do() {
    let w = watch(&[0]);
    assert_eq!(chosen(&w, 3), Some(0));
    // With several fresh ones the oldest of them shows the most.
    assert_eq!(chosen(&watch(&[100, 102]), 103), Some(100));
    assert_eq!(chosen(&watch(&[]), 3), None);
}

#[test]
fn a_look_from_long_ago_shows_nothing_about_now() {
    let w = watch(&[0, 30]);
    assert_eq!(chosen(&w, 200), None);
    // After a long time at the line there is an old look and a fresh one.
    assert_eq!(chosen(&watch(&[0, 198]), 200), Some(198));
}
