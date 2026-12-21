//! How many processes of a group one action hits.

use super::{Temp, KB, WEB, WORK};
use crate::termination::choice::{choose, Demand};
use crate::termination::snapshot::Sizes;
use crate::GIB;

const fn demand(need: u64, least: usize) -> Demand<'static> {
    Demand {
        need,
        least,
        before: None,
        earlier: None,
    }
}

const fn racing(before: &Sizes, need: u64, least: usize) -> Demand<'_> {
    Demand {
        need,
        least,
        before: Some(before),
        earlier: None,
    }
}

fn pids(demand: &Demand<'_>, t: &Temp, group: &str) -> Vec<u32> {
    let groups = t.census();
    choose(&groups[group], demand)
        .iter()
        .map(|entry| entry.pid)
        .collect()
}

#[test]
fn nuke_of_growing_processes_goes_at_once() {
    let t = Temp::new();
    let mut before = Sizes::new();
    // One process per core, all growing. Next to them an editor that is larger than
    // each of them but does nothing, the parent process and the shell.
    for i in 0..14 {
        let kb = 1_400_000 + u64::from(i) * 10000;
        t.item(30000 + i, "python3", kb, WORK, 1000, 0);
        before.insert(30000 + i, (kb - 200_000) * KB);
    }
    t.item(30050, "editor", 2_000_000, WORK, 1000, 0);
    before.insert(30050, 2_000_000 * KB);
    t.item(30100, "python3", 9000, WORK, 1000, 0);
    t.item(30101, "bash", 5000, WORK, 1000, 0);
    t.item(30200, "browser", 3_000_000, WEB, 1000, 0);
    let all = pids(&racing(&before, 0, 1), &t, WORK);
    assert_eq!(all.len(), 14);
    assert!(all.iter().all(|pid| (30000..30014).contains(pid)));
    // Without haste only as many as the need asks for, the largest first.
    let some = pids(&demand(5 * GIB, 1), &t, WORK);
    assert_eq!(some, [30050, 30013, 30012, 30011]);
}

#[test]
fn runaway_tab_spares_the_rest_of_the_browser() {
    let t = Temp::new();
    t.item(31001, "browser", 900_000, WEB, 1000, 100);
    t.item(31002, "tab", 9_000_000, WEB, 1000, 300);
    t.item(31003, "tab", 4_000_000, WEB, 1000, 300);
    t.item(31004, "tab", 300_000, WEB, 1000, 300);
    // One tab is running away. A second large one stands still, a small one grows
    // a little the way tabs do.
    let before = Sizes::from([
        (31001, 900_000 * KB),
        (31002, 8_000_000 * KB),
        (31003, 4_000_000 * KB),
        (31004, 290_000 * KB),
    ]);
    assert_eq!(pids(&racing(&before, 0, 1), &t, WEB), [31002]);
}

#[test]
fn held_back_hog_goes_at_once_too() {
    let t = Temp::new();
    let (mut before, mut earlier) = (Sizes::new(), Sizes::new());
    // The kernel is holding the hog back. In the last moments only some of its
    // processes got ahead, three of them did not move at all.
    for i in 0..14 {
        t.item(36000 + i, "python3", 1_200_000, WORK, 1000, 0);
        let moved = if i < 3 { 0 } else { 150_000 };
        before.insert(36000 + i, (1_200_000 - moved) * KB);
    }
    // The editor next to them was there half a minute ago, the hog was not.
    t.item(36050, "editor", 2_000_000, WORK, 1000, 0);
    before.insert(36050, 2_000_000 * KB);
    earlier.insert(36050, 1_990_000 * KB);
    let moments = pids(&racing(&before, 0, 1), &t, WORK);
    assert_eq!(moments.len(), 11);
    let demand = Demand {
        need: 0,
        least: 1,
        before: Some(&before),
        earlier: Some(&earlier),
    };
    let all = pids(&demand, &t, WORK);
    assert_eq!(all.len(), 14);
    assert!(all.iter().all(|pid| (36000..36014).contains(pid)));
}

#[test]
fn growth_of_half_a_minute_ago_does_not_cost_the_rest_of_the_browser() {
    let t = Temp::new();
    t.item(37001, "browser", 900_000, WEB, 1000, 100);
    t.item(37002, "tab", 9_000_000, WEB, 1000, 300);
    t.item(37003, "tab", 4_000_000, WEB, 1000, 300);
    t.item(37004, "tab", 400_000, WEB, 1000, 300);
    let before = Sizes::from([
        (37001, 900_000 * KB),
        (37002, 8_000_000 * KB),
        (37003, 4_000_000 * KB),
        (37004, 400_000 * KB),
    ]);
    // Since the last regular look one tab ran away, one loaded a page and one was
    // opened. Neither of the two comes close to a quarter of the runaway one.
    let earlier = Sizes::from([
        (37001, 900_000 * KB),
        (37002, 2_000_000 * KB),
        (37003, 3_500_000 * KB),
    ]);
    let demand = Demand {
        need: 0,
        least: 1,
        before: Some(&before),
        earlier: Some(&earlier),
    };
    assert_eq!(pids(&demand, &t, WEB), [37002]);
}

#[test]
fn new_processes_count_in_full() {
    let t = Temp::new();
    t.item(33001, "worker", 800_000, WORK, 1000, 0);
    t.item(33002, "worker", 300_000, WORK, 1000, 0);
    t.item(33003, "worker", 280_000, WORK, 1000, 0);
    // Two of them did not exist a moment ago.
    let before = Sizes::from([(33001, 800_000 * KB)]);
    assert_eq!(pids(&racing(&before, 0, 1), &t, WORK), [33002, 33003]);
    // If nobody grew, the score decides as usual.
    let same = Sizes::from([
        (33001, 800_000 * KB),
        (33002, 300_000 * KB),
        (33003, 280_000 * KB),
    ]);
    assert_eq!(pids(&racing(&same, 0, 1), &t, WORK), [33001]);
}

#[test]
fn growing_ones_first_then_by_score_up_to_the_need() {
    let t = Temp::new();
    t.item(35001, "worker", 900_000, WORK, 1000, 0);
    t.item(35002, "worker", 700_000, WORK, 1000, 0);
    t.item(35003, "worker", 300_000, WORK, 1000, 0);
    let before = Sizes::from([
        (35001, 900_000 * KB),
        (35002, 700_000 * KB),
        (35003, 100_000 * KB),
    ]);
    // The growing one alone does not get RAM back below the line.
    assert_eq!(pids(&racing(&before, GIB, 1), &t, WORK), [35003, 35001]);
    // The same group is up again: at least as many as the ladder asks for.
    assert_eq!(
        pids(&racing(&before, 0, 3), &t, WORK),
        [35003, 35001, 35002]
    );
}

#[test]
fn guess_takes_one_and_repeats_take_more() {
    let t = Temp::new();
    for i in 0..5 {
        let kb = 500_000 + u64::from(i) * 1000;
        t.item(32000 + i, "tab", kb, WEB, 1000, 300);
    }
    assert_eq!(pids(&demand(0, 1), &t, WEB), [32004]);
    // If the same group is up again right away, more are hit.
    assert_eq!(pids(&demand(0, 4), &t, WEB).len(), 4);
    assert_eq!(pids(&demand(0, 99), &t, WEB).len(), 5);
    // Zero as the minimum still hits one.
    assert_eq!(pids(&demand(0, 0), &t, WEB).len(), 1);
}

#[test]
fn never_more_than_the_cap() {
    let t = Temp::new();
    for i in 0..200 {
        t.item(34000 + i, "worker", 100_000, WORK, 1000, 0);
    }
    assert_eq!(pids(&demand(u64::MAX, 500), &t, WORK).len(), 128);
    // All of them new and growing: the cap holds here too.
    assert_eq!(pids(&racing(&Sizes::new(), 0, 1), &t, WORK).len(), 128);
}
