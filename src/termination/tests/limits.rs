//! Thresholds and the budget of actions.

use crate::termination::budget::Budget;
use crate::termination::limits::{critical, high, kill_at, MAX_ACTIONS};
use crate::GIB;
use std::time::Duration;

#[test]
fn exact_threshold_and_no_rounding() {
    assert!(!high(100_000, 10_001, 90));
    assert!(high(100_000, 10_000, 90));
    assert!(high(100_000, 9_999, 90));
    assert!(high(16 * GIB, 0, 90));
    assert!(!high(0, 0, 90));
    assert!(!high(50, 60, 90));
    assert!(!high(100, 11, 90));
}

#[test]
fn threshold_is_adjustable() {
    assert!(!high(1000, 51, 95));
    assert!(high(1000, 50, 95));
    assert!(high(1000, 300, 70));
    assert!(!high(1000, 301, 70));
    for bad in ["69", "98", "100", "-5", "neunzig", ""] {
        assert!(kill_at(bad).is_err());
    }
    assert_eq!(kill_at("70").unwrap(), 70);
    assert_eq!(kill_at("97").unwrap(), 97);
}

#[test]
fn critical_is_half_the_margin() {
    assert!(!critical(1000, 51, 90));
    assert!(critical(1000, 50, 90));
    assert!(critical(1000, 0, 90));
    assert!(!critical(1000, 26, 95));
    assert!(critical(1000, 25, 95));
    // Critical always also means: line reached.
    for avail in 0..=1000 {
        assert!(!critical(1000, avail, 90) || high(1000, avail, 90));
    }
}

#[test]
fn budget_gap_and_cap() {
    let mut b = Budget::default();
    for i in 0..MAX_ACTIONS as u64 {
        let now = Duration::from_secs(i * 3);
        assert!(b.rested(now, false) && b.may_guess(now));
        b.sent(now, true);
        assert!(!b.rested(now + Duration::from_secs(2), false));
        // At critical RAM only a short pause counts.
        assert!(!b.rested(now + Duration::from_millis(400), true));
        assert!(b.rested(now + Duration::from_millis(500), true));
        assert_eq!(
            b.may_guess(now + Duration::from_millis(500)),
            i + 1 < MAX_ACTIONS as u64
        );
    }
    // Without a culprit the cap per minute holds at critical RAM too.
    assert!(!b.may_guess(Duration::from_secs(59)));
    assert!(b.may_guess(Duration::from_secs(60)));
}

#[test]
fn known_culprit_is_never_capped() {
    // A hog made of many processes takes more than eight signals. With a cap on those
    // it would be over after eight, and RAM would fill up.
    let mut b = Budget::default();
    for i in 0..100 {
        let now = Duration::from_millis(i * 500);
        assert!(b.rested(now, true), "{i}");
        b.sent(now, false);
        assert!(!b.rested(now + Duration::from_millis(499), true));
        assert!(b.may_guess(now));
    }
}

#[test]
fn early_action_keeps_its_distance_but_never_delays_the_line() {
    let s = Duration::from_secs;
    let mut b = Budget::default();
    assert!(b.may_lead(s(0)));
    b.lead(s(10), false);
    // No second early action right away, but the action at the line is free.
    assert!(!b.may_lead(s(12)));
    assert!(b.rested(s(10), false));
    assert!(b.may_lead(s(13)));
    // After an action at the line the early one waits as well.
    b.sent(s(20), false);
    assert!(!b.may_lead(s(22)));
    assert!(b.may_lead(s(23)));
}
