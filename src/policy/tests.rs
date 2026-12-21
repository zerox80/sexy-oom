//! Tests for budget, interval and regulation.

use super::buffer::percent;
use super::plan::plan;
use super::regulator::Regulator;
use crate::metrics::{Psi, Sample};
use crate::{policy, termination, GIB, MIB};

#[test]
fn measures_faster_near_the_kill_line() {
    let total = 32 * GIB;
    let line = percent(total, 10);
    let rate = policy::fill_rate(4);
    assert_eq!(rate, 6 * GIB);
    let pause = |avail, kill_at| policy::pause_ms(total, avail, kill_at, rate, 0);
    assert_eq!(pause(total, 90), 1000);
    assert_eq!(pause(line + 6 * GIB, 90), 1000);
    assert_eq!(pause(line + 3 * GIB, 90), 500);
    assert_eq!(pause(line + 1200 * MIB, 90), 195);
    assert_eq!(pause(line, 90), 50);
    assert_eq!(pause(0, 90), 50);
    // With a later kill line there is more time at the same level.
    assert!(pause(line + GIB, 95) > pause(line + GIB, 90));
}

#[test]
fn measures_faster_while_ram_is_falling() {
    let total = 32 * GIB;
    let line = percent(total, 10);
    // Many cores fill faster than a single one could.
    let rate = policy::fill_rate(16);
    assert_eq!(rate, 20 * GIB);
    let pause = |avail, fall| policy::pause_ms(total, avail, 90, rate, fall);
    assert_eq!(pause(line + 10 * GIB, 0), 500);
    // While RAM is falling, the target is the point one second before the line:
    // that is where the guard may already act.
    assert_eq!(pause(line + 10 * GIB, 8 * GIB), 100);
    // A measured fall counts twice once it is above the assumed fill rate.
    assert_eq!(pause(line + 18 * GIB, 16 * GIB), 62);
    // Once the line is within three seconds at that pace, the guard measures at
    // least ten times per second. Further away it keeps its interval.
    assert_eq!(pause(line + 26 * GIB, 16 * GIB), 100);
    assert_eq!(pause(line + 10 * GIB, GIB), 450);
    assert_eq!(pause(line + 10 * GIB, 16 * GIB), 20);
    // Just before and at the line: 50 measurements per second while RAM is falling.
    assert_eq!(pause(line + 100 * MIB, 16 * GIB), 20);
    assert_eq!(pause(line, 3 * GIB), 20);
    assert_eq!(pause(line, 100 * MIB), 50);
    // Even absurd values give an interval and no overflow.
    assert_eq!(policy::pause_ms(total, total, 90, 0, 0), 1000);
    assert_eq!(policy::pause_ms(total, total, 90, u64::MAX, u64::MAX), 20);
    assert_eq!(policy::fill_rate(usize::MAX), u64::MAX);
}

#[test]
fn no_double_counting() {
    let s = Sample::example(13);
    let mut big = s.clone();
    big.swaps.as_mut().unwrap()[0].total = 1024 * GIB;
    assert_eq!(plan(&s, 10).high, plan(&big, 10).high);
}

#[test]
fn page_cache_of_the_group_does_not_close_the_limit_early() {
    // The numbers of a real run: 30.84 GiB of RAM, the apps hold 23.3 GiB, but more
    // than half of RAM is available, because much of that is page cache.
    let mut s = Sample::example(0);
    s.total = 31580 * MIB;
    s.current = 23860 * MIB;
    s.avail = 17960 * MIB;
    let p = plan(&s, 15);
    // The limit only takes hold once the reserve is reached, not 3 GiB into a hog.
    let room = s.avail - percent(s.total, 15);
    assert!(p.high >= (s.current + room).min(s.total));
    assert!(p.high - s.current > 7 * GIB);
    // Without that overlap it is use plus room, as before.
    let expected = 12 * GIB + percent(16 * GIB, 5);
    let high = plan(&Sample::example(15), 10).high;
    assert!(high >= expected && high < expected + 65536);
    // More than all of RAM is never set.
    assert_eq!(plan(&Sample::example(60), 10).high, 16 * GIB);
}

#[test]
fn exact_ten_percent() {
    let s = Sample::example(10);
    assert_eq!(s.avail, percent(16 * GIB, 10));
    assert_eq!(plan(&s, 10).high, 12 * GIB);
    assert!(termination::high(s.total, s.avail, 90));
    assert_eq!(plan(&Sample::example(9), 10).reclaim, 64 * MIB);
    assert_eq!(plan(&Sample::example(11), 10).reclaim, 64 * MIB);
    assert_eq!(plan(&Sample::example(12), 10).reclaim, 0);
}

#[test]
fn matrix_budget_and_reclaim_bounds() {
    for total in [512 * MIB, 4 * GIB, 16 * GIB, 128 * GIB] {
        for reserve in [5, 10, 15, 40] {
            for avail in 0..=100 {
                for current in [0, 5, 30, 70, 95, 100] {
                    let mut s = Sample::example(0);
                    s.total = total;
                    s.avail = percent(total, avail);
                    s.current = percent(total, current);
                    let p = plan(&s, reserve);
                    assert!(p.high >= s.current);
                    assert_eq!(p.high % 65536, 0);
                    assert!(p.reclaim <= 64 * MIB && p.reclaim <= total / 200);
                    assert!(p.reclaim <= percent(total, reserve.max(12)).saturating_sub(s.avail));
                }
            }
        }
    }
}

#[test]
fn high_psi_disables_reclaim() {
    for pressure in [
        None,
        Some(Psi {
            some: 10.0,
            full: 0.0,
        }),
        Some(Psi {
            some: 5.0,
            full: 2.0,
        }),
    ] {
        let mut s = Sample::example(8);
        s.sys_psi = pressure;
        assert_eq!(plan(&s, 10).reclaim, 0);
        let mut s = Sample::example(8);
        s.app_psi = pressure;
        assert_eq!(plan(&s, 10).reclaim, 0);
    }
}

#[test]
fn growth_budget_and_debounce() {
    let mut r = Regulator::default();
    let s = Sample::example(15);
    let high = r.limit(0, &s, &plan(&s, 10), 10).unwrap();
    let expected = 12 * GIB + percent(16 * GIB, 5);
    assert!(high >= expected && high < expected + 65536);
    let s = Sample::example(8);
    assert!(r.limit(1, &s, &plan(&s, 10), 10).is_none());
    assert_eq!(r.limit(3, &s, &plan(&s, 10), 10), Some(12 * GIB));
    let s = Sample::example(15);
    assert_eq!(r.limit(6, &s, &plan(&s, 10), 10), Some(high));
}

#[test]
fn does_not_follow_runaway_growth() {
    let mut r = Regulator::default();
    for sec in 0..4 {
        let mut s = Sample::example(7);
        s.current += sec * GIB;
        r.limit(sec * 4, &s, &plan(&s, 10), 10);
        assert_eq!(r.last_high, Some(12 * GIB));
    }
}

#[test]
fn one_relief_for_stalled_group() {
    let mut r = Regulator::default();
    let mut s = Sample::example(7);
    r.limit(0, &s, &plan(&s, 10), 10);
    s.app_psi = Some(Psi {
        some: 12.0,
        full: 3.0,
    });
    assert_eq!(r.limit(4, &s, &plan(&s, 10), 10), Some(12 * GIB + 32 * MIB));
    s.current += GIB;
    assert!(r.limit(8, &s, &plan(&s, 10), 10).is_none());
}

#[test]
fn relief_is_a_value_the_kernel_keeps_as_it_is() {
    // A machine with 1.4 GiB: half a percent of that is not a whole number of pages.
    let mut r = Regulator::default();
    let mut s = Sample::example(0);
    s.total = 1_477_932 * 1024;
    s.current = GIB;
    s.avail = percent(s.total, 12);
    r.limit(0, &s, &plan(&s, 15), 15);
    let before = r.last_high.unwrap();
    s.app_psi = Some(Psi {
        some: 12.0,
        full: 3.0,
    });
    let high = r.limit(4, &s, &plan(&s, 15), 15).unwrap();
    assert!(high > before);
    assert_eq!(high % 4096, 0);
}

#[test]
fn squeezed_group_keeps_its_limit() {
    let mut r = Regulator::default();
    let s = Sample::example(15);
    r.limit(0, &s, &plan(&s, 10), 10);
    // The reserve is undershot: the group must not grow any further.
    let mut s = Sample::example(7);
    assert_eq!(r.limit(3, &s, &plan(&s, 10), 10), Some(12 * GIB));
    // Something outside the group fills RAM, the kernel swaps the group out.
    // If the limit followed it down, the group would never get its memory back.
    for (step, current) in [8, 4, 2].into_iter().enumerate() {
        s.current = current * GIB;
        s.avail = percent(s.total, 3);
        let now = 6 + 3 * step as u64;
        assert!(r.limit(now, &s, &plan(&s, 10), 10).is_none());
        assert_eq!(r.last_high, Some(12 * GIB));
    }
}

#[test]
fn limit_opens_faster_than_it_closes() {
    let mut r = Regulator::default();
    let s = Sample::example(15);
    r.limit(0, &s, &plan(&s, 10), 10);
    let short = Sample::example(7);
    assert!(r.limit(2, &short, &plan(&short, 10), 10).is_none());
    assert_eq!(r.limit(3, &short, &plan(&short, 10), 10), Some(12 * GIB));
    let roomy = Sample::example(60);
    assert!(r.limit(3, &roomy, &plan(&roomy, 10), 10).is_none());
    assert!(r
        .limit(4, &roomy, &plan(&roomy, 10), 10)
        .is_some_and(|high| high > 12 * GIB));
}

#[test]
fn delay_and_pause_after_misses() {
    let mut r = Regulator::default();
    assert!(!r.due(0, GIB, true));
    assert!(!r.due(1, GIB, true));
    for now in [2, 4, 6] {
        assert!(r.due(now, GIB, true));
        r.requested(now, GIB, 40 * MIB, true);
        assert!(!r.due(now + 1, GIB, true));
    }
    assert!(!r.due(8, GIB, true));
    assert!(!r.due(37, GIB, true));
    assert!(r.due(38, GIB, true));
    r.requested(38, GIB, MIB, false);
    assert!(!r.due(67, GIB, true));
    assert!(r.due(68, GIB, true));
}

#[test]
fn delay_reset_after_recovery() {
    let mut r = Regulator::default();
    assert!(!r.due(0, GIB, true));
    assert!(!r.due(1, GIB, false));
    assert!(!r.due(2, GIB, true));
    assert!(r.due(4, GIB, true));
}
